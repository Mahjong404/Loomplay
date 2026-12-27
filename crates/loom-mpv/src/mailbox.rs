//! 3-Slot Mailbox with strict raw-HRESULT `IDXGIKeyedMutex` synchronization,
//! stale `Published` reclamation, pause-held `Displayed` slot, and resize generation retirement.

use crate::dxgi::{KeyedMutexAcquire, acquire_keyed_mutex_strict};
use anyhow::{Context, Result};
use std::sync::Mutex;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device, ID3D11ShaderResourceView,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIKeyedMutex, IDXGIResource};
use windows::core::Interface;

/// Ownership state of each mailbox slot:
/// - `Free`: KeyedMutex rests at key `0` (available for mpv producer).
/// - `Writing`: mpv producer holds key `0` (rendering).
/// - `Published`: KeyedMutex rests at key `1` (ready for consumer or reclaimable if stale).
/// - `Displayed`: consumer holds key `1` across pause/hover/blur redraws until a newer frame arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    Free,
    Writing,
    Published,
    Displayed,
}

/// Pure, GPU-free 3-slot scheduling state machine (independently unit-tested).
#[derive(Debug, Clone)]
pub struct MailboxSchedule {
    pub states: [SlotState; 3],
    pub latest_published: Option<usize>,
    pub displayed: Option<usize>,
}

impl Default for MailboxSchedule {
    fn default() -> Self {
        Self {
            states: [SlotState::Free; 3],
            latest_published: None,
            displayed: None,
        }
    }
}

impl MailboxSchedule {
    /// Claims a slot for the producer. Returns `(slot_idx, acquire_key)`.
    /// Never touches the consumer's `Displayed` slot.
    pub fn claim_write(&mut self) -> Option<(usize, u64)> {
        if let Some(idx) = (0..3).find(|&i| self.states[i] == SlotState::Free) {
            self.states[idx] = SlotState::Writing;
            return Some((idx, 0));
        }
        let latest = self.latest_published;
        if let Some(idx) =
            (0..3).find(|&i| self.states[i] == SlotState::Published && Some(i) != latest)
        {
            self.states[idx] = SlotState::Writing;
            return Some((idx, 1));
        }
        if let Some(idx) = latest
            && self.states[idx] == SlotState::Published
        {
            self.latest_published = None;
            self.states[idx] = SlotState::Writing;
            return Some((idx, 1));
        }
        None
    }

    pub fn complete_write(&mut self, idx: usize, published: bool) {
        if published {
            self.states[idx] = SlotState::Published;
            self.latest_published = Some(idx);
        } else {
            self.states[idx] = SlotState::Free;
        }
    }

    /// Commits a consumer swap to `new_idx` after strict `AcquireSync(1, 0) == S_OK`.
    /// Returns the previously displayed slot index (if any) that must now be released to key `0`.
    pub fn commit_display_swap(&mut self, new_idx: usize) -> Option<usize> {
        let old = self.displayed.take();
        if let Some(old_idx) = old {
            self.states[old_idx] = SlotState::Free;
        }
        self.states[new_idx] = SlotState::Displayed;
        self.displayed = Some(new_idx);
        if self.latest_published == Some(new_idx) {
            self.latest_published = None;
        }
        old
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MailboxStats {
    pub size: [u32; 2],
    pub generation: u64,
    pub writer_timeouts: u64,
    pub reader_timeouts: u64,
    pub abandoned: u64,
}

struct MailboxSlot {
    mpv_tex: ID3D11Texture2D,
    mpv_mutex: IDXGIKeyedMutex,
    _consumer_tex: ID3D11Texture2D,
    consumer_srv: ID3D11ShaderResourceView,
    consumer_mutex: IDXGIKeyedMutex,
}

unsafe impl Send for MailboxSlot {}
unsafe impl Sync for MailboxSlot {}

impl MailboxSlot {
    fn new(mpv_dev: &ID3D11Device, consumer_dev: &ID3D11Device, w: u32, h: u32) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w.max(2),
            Height: h.max(2),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
        };
        unsafe {
            let mut mpv_tex: Option<ID3D11Texture2D> = None;
            mpv_dev
                .CreateTexture2D(&desc, None, Some(&mut mpv_tex))
                .context("CreateTexture2D (shared keyed mutex)")?;
            let mpv_tex = mpv_tex.context("CreateTexture2D returned null")?;
            let mpv_mutex: IDXGIKeyedMutex = mpv_tex.cast()?;
            let res: IDXGIResource = mpv_tex.cast()?;
            let handle = res.GetSharedHandle()?;

            let mut consumer_tex: Option<ID3D11Texture2D> = None;
            consumer_dev
                .OpenSharedResource(handle, &mut consumer_tex)
                .context("OpenSharedResource on consumer ID3D11Device")?;
            let consumer_tex = consumer_tex.context("OpenSharedResource returned null")?;
            let consumer_mutex: IDXGIKeyedMutex = consumer_tex.cast()?;
            let mut consumer_srv: Option<ID3D11ShaderResourceView> = None;
            consumer_dev.CreateShaderResourceView(&consumer_tex, None, Some(&mut consumer_srv))?;

            Ok(Self {
                mpv_tex,
                mpv_mutex,
                _consumer_tex: consumer_tex,
                consumer_srv: consumer_srv.context("CreateShaderResourceView returned null")?,
                consumer_mutex,
            })
        }
    }
}

struct MailboxPool {
    generation: u64,
    w: u32,
    h: u32,
    slots: [MailboxSlot; 3],
    schedule: MailboxSchedule,
}

impl MailboxPool {
    fn new(
        generation: u64,
        mpv_dev: &ID3D11Device,
        consumer_dev: &ID3D11Device,
        w: u32,
        h: u32,
    ) -> Result<Self> {
        let w = w.max(2);
        let h = h.max(2);
        Ok(Self {
            generation,
            w,
            h,
            slots: [
                MailboxSlot::new(mpv_dev, consumer_dev, w, h)?,
                MailboxSlot::new(mpv_dev, consumer_dev, w, h)?,
                MailboxSlot::new(mpv_dev, consumer_dev, w, h)?,
            ],
            schedule: MailboxSchedule::default(),
        })
    }

    fn release_displayed(&mut self) {
        if let Some(d) = self.schedule.displayed.take() {
            unsafe {
                let _ = self.slots[d].consumer_mutex.ReleaseSync(0);
            }
            self.schedule.states[d] = SlotState::Free;
        }
    }
}

struct MailboxInner {
    active: MailboxPool,
    /// Retired previous-generation pool kept alive only while the new generation has not yet
    /// published its first frame, eliminating resize black flashes.
    retiring: Option<MailboxPool>,
    writer_timeouts: u64,
    reader_timeouts: u64,
    abandoned: u64,
}

pub struct VideoMailbox {
    inner: Mutex<MailboxInner>,
}

impl VideoMailbox {
    pub fn new(
        mpv_dev: &ID3D11Device,
        consumer_dev: &ID3D11Device,
        w: u32,
        h: u32,
    ) -> Result<Self> {
        Ok(Self {
            inner: Mutex::new(MailboxInner {
                active: MailboxPool::new(1, mpv_dev, consumer_dev, w, h)?,
                retiring: None,
                writer_timeouts: 0,
                reader_timeouts: 0,
                abandoned: 0,
            }),
        })
    }

    /// Allocates a fresh generation of 3 shared textures (for resize or Device Lost recovery).
    /// Retains the previous pool's currently displayed frame until the first frame of the new
    /// generation is published (unless `drop_old_immediately` is true, e.g. on Device Lost).
    /// Returns `Ok(None)` when the requested dimensions already match the active pool and
    /// `force_rebuild` is false.
    pub fn rebuild(
        &self,
        mpv_dev: &ID3D11Device,
        consumer_dev: &ID3D11Device,
        w: u32,
        h: u32,
        drop_old_immediately: bool,
        force_rebuild: bool,
    ) -> Result<Option<u64>> {
        let w = w.max(2);
        let h = h.max(2);
        let mut g = self.inner.lock().unwrap();
        if !force_rebuild && !drop_old_immediately && g.active.w == w && g.active.h == h {
            return Ok(None);
        }
        let next_gen = g.active.generation + 1;
        let new_pool = MailboxPool::new(next_gen, mpv_dev, consumer_dev, w, h)?;
        if let Some(mut old_retiring) = g.retiring.take() {
            old_retiring.release_displayed();
        }
        let mut prev = std::mem::replace(&mut g.active, new_pool);
        if drop_old_immediately || prev.schedule.displayed.is_none() {
            prev.release_displayed();
        } else {
            g.retiring = Some(prev);
        }
        Ok(Some(next_gen))
    }

    /// Producer claims a writable slot from the active generation.
    pub fn begin_write(&self) -> Option<(u64, usize, u64, ID3D11Texture2D, IDXGIKeyedMutex)> {
        let mut g = self.inner.lock().unwrap();
        let gen_id = g.active.generation;
        let (idx, key) = g.active.schedule.claim_write()?;
        Some((
            gen_id,
            idx,
            key,
            g.active.slots[idx].mpv_tex.clone(),
            g.active.slots[idx].mpv_mutex.clone(),
        ))
    }

    pub fn finish_write(
        &self,
        generation: u64,
        idx: usize,
        published: bool,
        was_timeout: bool,
        was_abandoned: bool,
    ) {
        let mut g = self.inner.lock().unwrap();
        if was_timeout {
            g.writer_timeouts += 1;
        }
        if was_abandoned {
            g.abandoned += 1;
        }
        if g.active.generation == generation {
            g.active.schedule.complete_write(idx, published);
        }
    }

    /// Consumer acquires the newest `Published` slot via strict `S_OK`, swapping ownership and
    /// releasing any previous `Displayed` slot. On pause/hover redraws with no new frame, safely
    /// returns the currently held `Displayed` SRV (or retiring generation's frame during resize).
    pub fn acquire_for_display(&self) -> (Option<ID3D11ShaderResourceView>, bool) {
        let mut g = self.inner.lock().unwrap();
        let mut switched = false;

        if let Some(new_idx) = g.active.schedule.latest_published {
            let km = g.active.slots[new_idx].consumer_mutex.clone();
            match acquire_keyed_mutex_strict(&km, 1, 0) {
                KeyedMutexAcquire::Acquired => {
                    if let Some(old_idx) = g.active.schedule.commit_display_swap(new_idx) {
                        unsafe {
                            let _ = g.active.slots[old_idx].consumer_mutex.ReleaseSync(0);
                        }
                    }
                    // First frame of the new generation is ready: safely retire old pool
                    if let Some(mut old_pool) = g.retiring.take() {
                        old_pool.release_displayed();
                    }
                    switched = true;
                }
                KeyedMutexAcquire::Timeout => {
                    g.reader_timeouts += 1;
                }
                KeyedMutexAcquire::Abandoned => {
                    g.abandoned += 1;
                }
                KeyedMutexAcquire::Error(_) => {}
            }
        }

        if let Some(idx) = g.active.schedule.displayed {
            return (Some(g.active.slots[idx].consumer_srv.clone()), switched);
        }
        if let Some(ref retiring) = g.retiring
            && let Some(idx) = retiring.schedule.displayed
        {
            return (Some(retiring.slots[idx].consumer_srv.clone()), false);
        }
        (None, false)
    }

    pub fn stats(&self) -> MailboxStats {
        let g = self.inner.lock().unwrap();
        MailboxStats {
            size: [g.active.w, g.active.h],
            generation: g.active.generation,
            writer_timeouts: g.writer_timeouts,
            reader_timeouts: g.reader_timeouts,
            abandoned: g.abandoned,
        }
    }

    pub fn shutdown_consumer(&self) {
        let mut g = self.inner.lock().unwrap();
        g.active.release_displayed();
        if let Some(mut old) = g.retiring.take() {
            old.release_displayed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producer_outpacing_consumer_reclaims_stale_slot_without_blocking() {
        let mut s = MailboxSchedule::default();

        // Publish frame 1 into slot 0, consumer displays slot 0
        let (i0, k0) = s.claim_write().unwrap();
        assert_eq!((i0, k0), (0, 0));
        s.complete_write(i0, true);
        assert_eq!(s.commit_display_swap(0), None);
        assert_eq!(s.displayed, Some(0));

        // Producer publishes frame 2 (slot 1) and frame 3 (slot 2) while consumer holds slot 0
        let (i1, k1) = s.claim_write().unwrap();
        assert_eq!((i1, k1), (1, 0));
        s.complete_write(i1, true);

        let (i2, k2) = s.claim_write().unwrap();
        assert_eq!((i2, k2), (2, 0));
        s.complete_write(i2, true);
        assert_eq!(s.latest_published, Some(2));

        // Producer publishes frame 4: must reclaim stale slot 1 (key 1), never touching displayed slot 0!
        let (i3, k3) = s.claim_write().unwrap();
        assert_eq!((i3, k3), (1, 1));
        assert_eq!(s.displayed, Some(0));
        s.complete_write(i3, true);
        assert_eq!(s.latest_published, Some(1));

        // Consumer swaps to newest slot 1 and releases previous displayed slot 0 back to Free
        let released = s.commit_display_swap(1);
        assert_eq!(released, Some(0));
        assert_eq!(s.states[0], SlotState::Free);
        assert_eq!(s.states[1], SlotState::Displayed);
    }

    #[test]
    fn paused_redraw_keeps_displayed_slot_held_and_never_corrupts_state() {
        let mut s = MailboxSchedule::default();
        let (i0, _) = s.claim_write().unwrap();
        s.complete_write(i0, true);
        assert_eq!(s.commit_display_swap(0), None);
        assert_eq!(s.displayed, Some(0));
        assert_eq!(s.latest_published, None);

        // During pause, no new frame is published; displayed remains pinned at slot 0
        // and any subsequent writer claim only uses Free slots 1 or 2.
        let (next_slot, next_key) = s.claim_write().unwrap();
        assert_ne!(next_slot, 0);
        assert_eq!(next_key, 0);
        assert_eq!(s.states[0], SlotState::Displayed);
    }
}
