//! 3-Slot Mailbox with strict raw-HRESULT `IDXGIKeyedMutex` synchronization,
//! stale `Published` reclamation, pause-held `Displayed` slot, continuous resize generation
//! retention, and strict consumer-device-generation isolation for `Device Lost` recovery.

use crate::dxgi::{KeyedMutexAcquire, acquire_keyed_mutex_strict};
use anyhow::{Context, Result};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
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
/// - `Writing`: mpv producer currently owns or is acquiring this slot.
/// - `Published`: KeyedMutex rests at key `1` (ready for consumer or reclaimable if stale).
/// - `Displayed`: consumer holds key `1` across pause/hover/blur redraws until a newer frame arrives.
/// - `Broken`: slot experienced `WAIT_ABANDONED` or a failed `ReleaseSync`; quarantined until rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    Free,
    Writing,
    Published,
    Displayed,
    Broken,
}

/// Explicit outcome of a producer write attempt so software slot state NEVER drifts from the
/// underlying `IDXGIKeyedMutex` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteFinish {
    /// Render succeeded AND `ReleaseSync(1)` returned `Ok(())` (mutex now waits on key `1`).
    Published,
    /// Mutex rests at key `0` (either render failed and `ReleaseSync(0)` succeeded,
    /// or `AcquireSync(0, ...)` timed out before acquiring).
    ReturnedFree,
    /// Producer failed to acquire a reclaimed `Published` slot (`AcquireSync(1, ...)` timed out):
    /// mutex STILL rests at key `1` and remains consumable.
    RestorePublished,
    /// `WAIT_ABANDONED` or failed `ReleaseSync`: slot quarantined as `Broken` until pool rebuild.
    Broken,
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
    /// Never touches the consumer's `Displayed` slot or any `Broken` slot.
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

    pub fn complete_write(&mut self, idx: usize, outcome: WriteFinish) {
        match outcome {
            WriteFinish::Published => {
                self.states[idx] = SlotState::Published;
                self.latest_published = Some(idx);
            }
            WriteFinish::ReturnedFree => {
                self.states[idx] = SlotState::Free;
                if self.latest_published == Some(idx) {
                    self.latest_published = None;
                }
            }
            WriteFinish::RestorePublished => {
                self.states[idx] = SlotState::Published;
                if self.latest_published.is_none() {
                    self.latest_published = Some(idx);
                }
            }
            WriteFinish::Broken => {
                self.states[idx] = SlotState::Broken;
                if self.latest_published == Some(idx) {
                    self.latest_published = None;
                }
            }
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

/// Pure, GPU-free model of continuous resize generation retirement (unit-tested for A -> B -> C).
#[derive(Debug, Clone)]
pub struct GenerationRetainer<T> {
    pub active: T,
    pub retiring: Option<T>,
}

impl<T> GenerationRetainer<T> {
    pub fn new(initial: T) -> Self {
        Self {
            active: initial,
            retiring: None,
        }
    }

    /// Replaces `active` with `next`.
    /// - When `drop_old_immediately` is true (Device Lost), drops both outgoing `active` and `retiring`.
    /// - Otherwise, if outgoing `active` has a valid displayed frame (`has_displayed`), it becomes
    ///   the new `retiring` generation (dropping any older `retiring`).
    /// - If outgoing `active` has NO displayed frame yet (continuous resize A -> B -> C before B
    ///   rendered/displayed), drops B and preserves A in `retiring` so no black flash occurs!
    pub fn push_generation<F, D>(
        &mut self,
        next: T,
        drop_old_immediately: bool,
        has_displayed: F,
        mut dispose: D,
    ) where
        F: Fn(&T) -> bool,
        D: FnMut(T),
    {
        let prev = std::mem::replace(&mut self.active, next);
        if drop_old_immediately {
            dispose(prev);
            if let Some(old_retiring) = self.retiring.take() {
                dispose(old_retiring);
            }
        } else if has_displayed(&prev) {
            if let Some(old_retiring) = self.retiring.take() {
                dispose(old_retiring);
            }
            self.retiring = Some(prev);
        } else {
            dispose(prev);
        }
    }

    pub fn retire_old_on_first_display<D>(&mut self, mut dispose: D)
    where
        D: FnMut(T),
    {
        if let Some(old) = self.retiring.take() {
            dispose(old);
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MailboxStats {
    pub size: [u32; 2],
    pub generation: u64,
    pub consumer_device_gen: u64,
    pub recovering: bool,
    pub writer_timeouts: u64,
    pub reader_timeouts: u64,
    pub abandoned: u64,
}

#[derive(Debug, Clone)]
pub struct DisplayAcquireResult {
    pub srv: Option<ID3D11ShaderResourceView>,
    pub switched: bool,
    pub needs_recovery: bool,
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
    pools: GenerationRetainer<MailboxPool>,
    consumer_device_gen: u64,
    recovering: bool,
    last_recovery_error: Option<String>,
    writer_timeouts: u64,
    reader_timeouts: u64,
    abandoned: u64,
}

pub struct VideoMailbox {
    inner: Mutex<MailboxInner>,
    abandoned_recovery_flag: AtomicBool,
}

impl VideoMailbox {
    pub fn new(
        mpv_dev: &ID3D11Device,
        consumer_dev: &ID3D11Device,
        consumer_device_gen: u64,
        w: u32,
        h: u32,
    ) -> Result<Self> {
        Ok(Self {
            inner: Mutex::new(MailboxInner {
                pools: GenerationRetainer::new(MailboxPool::new(1, mpv_dev, consumer_dev, w, h)?),
                consumer_device_gen,
                recovering: false,
                last_recovery_error: None,
                writer_timeouts: 0,
                reader_timeouts: 0,
                abandoned: 0,
            }),
            abandoned_recovery_flag: AtomicBool::new(false),
        })
    }

    /// Synchronously fences off old-device SRVs as soon as a consumer `Device Lost` or
    /// `WAIT_ABANDONED` recovery begins, preventing a new D3D11 device from ever touching SRVs
    /// created on a previous device generation.
    pub fn begin_recovery(&self) {
        let mut g = self.inner.lock().unwrap();
        g.recovering = true;
        g.pools.active.release_displayed();
        g.pools.retire_old_on_first_display(|mut old| {
            old.release_displayed();
        });
    }

    pub fn mark_recovery_failed(&self, err: String) {
        let mut g = self.inner.lock().unwrap();
        g.recovering = false;
        g.last_recovery_error = Some(err);
    }

    pub fn last_recovery_error(&self) -> Option<String> {
        self.inner.lock().unwrap().last_recovery_error.clone()
    }

    pub fn mark_abandoned_needs_recovery(&self) {
        self.abandoned_recovery_flag.store(true, Ordering::Release);
    }

    pub fn take_abandoned_recovery_flag(&self) -> bool {
        self.abandoned_recovery_flag.swap(false, Ordering::AcqRel)
    }

    /// Allocates a fresh generation of 3 shared textures (for resize or Device Lost recovery).
    /// Retains the last pool with a valid `Displayed` frame across continuous resizes (A -> B -> C)
    /// until the newest generation publishes & displays its first frame (unless `drop_old_immediately`
    /// is true on Device Lost).
    #[allow(clippy::too_many_arguments)]
    pub fn rebuild(
        &self,
        mpv_dev: &ID3D11Device,
        consumer_dev: &ID3D11Device,
        consumer_device_gen: u64,
        w: u32,
        h: u32,
        drop_old_immediately: bool,
        force_rebuild: bool,
    ) -> Result<Option<u64>> {
        let w = w.max(2);
        let h = h.max(2);
        let mut g = self.inner.lock().unwrap();
        if !force_rebuild
            && !drop_old_immediately
            && g.consumer_device_gen == consumer_device_gen
            && g.pools.active.w == w
            && g.pools.active.h == h
        {
            return Ok(None);
        }
        let next_gen = g.pools.active.generation + 1;
        let new_pool = MailboxPool::new(next_gen, mpv_dev, consumer_dev, w, h)?;
        g.pools.push_generation(
            new_pool,
            drop_old_immediately,
            |pool| pool.schedule.displayed.is_some(),
            |mut disposed| disposed.release_displayed(),
        );
        g.consumer_device_gen = consumer_device_gen;
        if drop_old_immediately {
            g.recovering = false;
            g.last_recovery_error = None;
            self.abandoned_recovery_flag.store(false, Ordering::Release);
        }
        Ok(Some(next_gen))
    }

    /// Producer claims a writable slot from the active generation.
    pub fn begin_write(&self) -> Option<(u64, usize, u64, ID3D11Texture2D, IDXGIKeyedMutex)> {
        let mut g = self.inner.lock().unwrap();
        if g.recovering {
            return None;
        }
        let gen_id = g.pools.active.generation;
        let (idx, key) = g.pools.active.schedule.claim_write()?;
        Some((
            gen_id,
            idx,
            key,
            g.pools.active.slots[idx].mpv_tex.clone(),
            g.pools.active.slots[idx].mpv_mutex.clone(),
        ))
    }

    pub fn finish_write(
        &self,
        generation: u64,
        idx: usize,
        outcome: WriteFinish,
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
        if g.pools.active.generation == generation {
            g.pools.active.schedule.complete_write(idx, outcome);
        }
    }

    /// Consumer acquires the newest `Published` slot via strict `S_OK`, enforcing that the active
    /// pool belongs to `expected_consumer_gen` and is not mid-recovery.
    pub fn acquire_for_display(&self, expected_consumer_gen: u64) -> DisplayAcquireResult {
        let mut g = self.inner.lock().unwrap();
        if g.recovering || g.consumer_device_gen != expected_consumer_gen {
            return DisplayAcquireResult {
                srv: None,
                switched: false,
                needs_recovery: false,
            };
        }

        let mut switched = false;
        let mut needs_recovery = self.abandoned_recovery_flag.load(Ordering::Acquire);

        if let Some(new_idx) = g.pools.active.schedule.latest_published {
            let km = g.pools.active.slots[new_idx].consumer_mutex.clone();
            match acquire_keyed_mutex_strict(&km, 1, 0) {
                KeyedMutexAcquire::Acquired => {
                    if let Some(old_idx) = g.pools.active.schedule.commit_display_swap(new_idx) {
                        let release_ok = unsafe {
                            g.pools.active.slots[old_idx]
                                .consumer_mutex
                                .ReleaseSync(0)
                                .is_ok()
                        };
                        if !release_ok {
                            g.pools.active.schedule.states[old_idx] = SlotState::Broken;
                            self.abandoned_recovery_flag.store(true, Ordering::Release);
                            needs_recovery = true;
                        }
                    }
                    // First frame of the new generation is ready: safely retire old pool.
                    g.pools.retire_old_on_first_display(|mut old_pool| {
                        old_pool.release_displayed();
                    });
                    switched = true;
                }
                KeyedMutexAcquire::Timeout => {
                    g.reader_timeouts += 1;
                }
                KeyedMutexAcquire::Abandoned => {
                    g.abandoned += 1;
                    g.pools.active.schedule.states[new_idx] = SlotState::Broken;
                    if g.pools.active.schedule.latest_published == Some(new_idx) {
                        g.pools.active.schedule.latest_published = None;
                    }
                    self.abandoned_recovery_flag.store(true, Ordering::Release);
                    needs_recovery = true;
                }
                KeyedMutexAcquire::Error(_) => {}
            }
        }

        if let Some(idx) = g.pools.active.schedule.displayed {
            return DisplayAcquireResult {
                srv: Some(g.pools.active.slots[idx].consumer_srv.clone()),
                switched,
                needs_recovery,
            };
        }
        if let Some(ref retiring) = g.pools.retiring
            && let Some(idx) = retiring.schedule.displayed
        {
            return DisplayAcquireResult {
                srv: Some(retiring.slots[idx].consumer_srv.clone()),
                switched: false,
                needs_recovery,
            };
        }
        DisplayAcquireResult {
            srv: None,
            switched: false,
            needs_recovery,
        }
    }

    pub fn stats(&self) -> MailboxStats {
        let g = self.inner.lock().unwrap();
        MailboxStats {
            size: [g.pools.active.w, g.pools.active.h],
            generation: g.pools.active.generation,
            consumer_device_gen: g.consumer_device_gen,
            recovering: g.recovering,
            writer_timeouts: g.writer_timeouts,
            reader_timeouts: g.reader_timeouts,
            abandoned: g.abandoned,
        }
    }

    pub fn shutdown_consumer(&self) {
        let mut g = self.inner.lock().unwrap();
        g.pools.active.release_displayed();
        g.pools.retire_old_on_first_display(|mut old| {
            old.release_displayed();
        });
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
        s.complete_write(i0, WriteFinish::Published);
        assert_eq!(s.commit_display_swap(0), None);
        assert_eq!(s.displayed, Some(0));

        // Producer publishes frame 2 (slot 1) and frame 3 (slot 2) while consumer holds slot 0
        let (i1, k1) = s.claim_write().unwrap();
        assert_eq!((i1, k1), (1, 0));
        s.complete_write(i1, WriteFinish::Published);

        let (i2, k2) = s.claim_write().unwrap();
        assert_eq!((i2, k2), (2, 0));
        s.complete_write(i2, WriteFinish::Published);
        assert_eq!(s.latest_published, Some(2));

        // Producer publishes frame 4: must reclaim stale slot 1 (key 1), never touching displayed slot 0!
        let (i3, k3) = s.claim_write().unwrap();
        assert_eq!((i3, k3), (1, 1));
        assert_eq!(s.displayed, Some(0));
        s.complete_write(i3, WriteFinish::Published);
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
        s.complete_write(i0, WriteFinish::Published);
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

    #[test]
    fn render_failure_reclaim_timeout_and_broken_preserve_key_invariants() {
        let mut s = MailboxSchedule::default();

        // 1. Render fails after acquiring key 0 -> ReleaseSync(0) -> ReturnedFree
        let (i0, k0) = s.claim_write().unwrap();
        assert_eq!((i0, k0), (0, 0));
        s.complete_write(i0, WriteFinish::ReturnedFree);
        assert_eq!(s.states[0], SlotState::Free);

        // 2. Publish slot 0, 1, 2; display slot 0; attempt to reclaim slot 1 (key 1) and timeout
        let (i0, _) = s.claim_write().unwrap();
        s.complete_write(i0, WriteFinish::Published);
        s.commit_display_swap(i0);
        let (i1, _) = s.claim_write().unwrap();
        s.complete_write(i1, WriteFinish::Published);
        let (i2, _) = s.claim_write().unwrap();
        s.complete_write(i2, WriteFinish::Published);

        let (reclaim_idx, reclaim_key) = s.claim_write().unwrap();
        assert_eq!((reclaim_idx, reclaim_key), (1, 1));
        s.complete_write(reclaim_idx, WriteFinish::RestorePublished);
        // Slot 1 must remain Published (key 1), never falsely marked Free!
        assert_eq!(s.states[1], SlotState::Published);

        // 3. Broken slot is quarantined and never reclaimed again
        let (b_idx, _) = s.claim_write().unwrap();
        s.complete_write(b_idx, WriteFinish::Broken);
        assert_eq!(s.states[b_idx], SlotState::Broken);
        let (next_idx, _) = s.claim_write().unwrap();
        assert_ne!(next_idx, b_idx);
    }

    #[test]
    fn continuous_resize_a_b_c_retains_last_displayed_generation() {
        #[derive(Debug, PartialEq)]
        struct FakePool {
            id: char,
            displayed: bool,
        }

        let mut retainer = GenerationRetainer::new(FakePool {
            id: 'A',
            displayed: true,
        });
        let mut disposed = Vec::new();

        // Resize A -> B (A had displayed frame, so A becomes retiring)
        retainer.push_generation(
            FakePool {
                id: 'B',
                displayed: false,
            },
            false,
            |p| p.displayed,
            |p| disposed.push(p.id),
        );
        assert_eq!(retainer.active.id, 'B');
        assert_eq!(retainer.retiring.as_ref().map(|p| p.id), Some('A'));
        assert!(disposed.is_empty());

        // Resize B -> C BEFORE B ever displayed a frame: B is dropped, A MUST stay in retiring!
        retainer.push_generation(
            FakePool {
                id: 'C',
                displayed: false,
            },
            false,
            |p| p.displayed,
            |p| disposed.push(p.id),
        );
        assert_eq!(retainer.active.id, 'C');
        assert_eq!(retainer.retiring.as_ref().map(|p| p.id), Some('A'));
        assert_eq!(disposed, vec!['B']);

        // Once C displays its first frame, A is retired cleanly.
        retainer.active.displayed = true;
        retainer.retire_old_on_first_display(|p| disposed.push(p.id));
        assert!(retainer.retiring.is_none());
        assert_eq!(disposed, vec!['B', 'A']);
    }
}
