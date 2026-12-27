//! Dedicated `libmpv` D3D11 `gpu-next` playback & render engine with Condvar-driven
//! producer thread, `gpu-shader-cache-dir`, and post-`Present()` `report_swap()`.

use crate::dxgi::{
    AdapterInfo, KeyedMutexAcquire, acquire_keyed_mutex_strict, create_d3d11_on_adapter,
    create_factory, find_adapter_by_luid,
};
use crate::mailbox::{MailboxStats, VideoMailbox};
use crate::mpv_ffi::{MPV_RENDER_RENDERER_GPU_NEXT, MpvApi, MpvHandle, MpvRenderContext};
use anyhow::{Context, Result};
use loom_player_core::presets::{HdrToneMappingPreset, InterpolationPreset, UpscalerPreset};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};
use windows::core::Interface;

struct RenderSignal {
    pending: Mutex<bool>,
    cvar: Condvar,
}

impl RenderSignal {
    fn new() -> Self {
        Self {
            pending: Mutex::new(true),
            cvar: Condvar::new(),
        }
    }

    fn notify(&self) {
        let mut p = self.pending.lock().unwrap();
        *p = true;
        self.cvar.notify_one();
    }
}

unsafe extern "C" fn on_mpv_update_callback(ctx: *mut std::ffi::c_void) {
    let sig = unsafe { &*(ctx as *const RenderSignal) };
    sig.notify();
}

#[derive(Debug, Clone)]
pub struct MpvEngineConfig {
    pub dll_path: PathBuf,
    pub data_root: PathBuf,
    pub initial_video_size: [u32; 2],
    pub adapter_luid: (u32, i32),
    pub hwdec: String,
    pub audio_enabled: bool,
    pub log_file: Option<PathBuf>,
}

pub struct MpvEngine {
    api: Arc<MpvApi>,
    mpv: Arc<MpvHandle>,
    adapter_info: AdapterInfo,
    mpv_dev: ID3D11Device,
    mailbox: Arc<VideoMailbox>,
    signal: Arc<RenderSignal>,
    swap_pending: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    frame_rx: async_channel::Receiver<()>,
    frame_tx: async_channel::Sender<()>,
    render_thread: Mutex<Option<JoinHandle<()>>>,
}

impl MpvEngine {
    pub fn start(config: MpvEngineConfig, consumer_dev: &ID3D11Device) -> Result<Self> {
        let factory = create_factory()?;
        let (adapter_info, adapter) =
            find_adapter_by_luid(&factory, config.adapter_luid.0, config.adapter_luid.1)?;
        let (mpv_dev, mpv_ctx) = create_d3d11_on_adapter(&adapter)?;
        let api = Arc::new(MpvApi::load(&config.dll_path)?);

        let shader_cache_dir = config.data_root.join("shader-cache");
        let _ = std::fs::create_dir_all(&shader_cache_dir);
        let _ = std::fs::create_dir_all(config.data_root.join("shaders"));

        let mpv = Arc::new(MpvHandle::new(api.clone())?);
        mpv.set_option_string("config", "no")?;
        mpv.set_option_string("config-dir", &config.data_root.to_string_lossy())?;
        mpv.set_option_string("load-scripts", "no")?;
        mpv.set_option_string("osc", "no")?;
        mpv.set_option_string("osd-bar", "no")?;
        mpv.set_option_string("osd-level", "0")?;
        mpv.set_option_string("idle", "yes")?;
        mpv.set_option_string("keep-open", "yes")?;
        mpv.set_option_string("vo", "libmpv")?;
        mpv.set_option_string("hwdec", &config.hwdec)?;
        mpv.set_option_string("target-colorspace-hint", "no")?;
        mpv.set_option_string("gpu-shader-cache", "yes")?;
        mpv.set_option_string("gpu-shader-cache-dir", &shader_cache_dir.to_string_lossy())?;
        if !config.audio_enabled {
            mpv.set_option_string("audio", "no")?;
        }
        if let Some(log_file) = &config.log_file {
            if let Some(parent) = log_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            mpv.set_option_string("log-file", &log_file.to_string_lossy())?;
            mpv.set_option_string("msg-level", "all=warn,vo=v,vd=v,libmpv_render=debug")?;
        }
        mpv.initialize()?;

        let mailbox = Arc::new(VideoMailbox::new(
            &mpv_dev,
            consumer_dev,
            config.initial_video_size[0],
            config.initial_video_size[1],
        )?);
        let signal = Arc::new(RenderSignal::new());
        let swap_pending = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (frame_tx, frame_rx) = async_channel::bounded::<()>(1);

        let render_thread = spawn_render_thread(
            api.clone(),
            mpv.clone(),
            mpv_dev.clone(),
            mpv_ctx,
            mailbox.clone(),
            signal.clone(),
            swap_pending.clone(),
            stop_flag.clone(),
            frame_tx.clone(),
        )?;

        Ok(Self {
            api,
            mpv,
            adapter_info,
            mpv_dev,
            mailbox,
            signal,
            swap_pending,
            stop_flag,
            frame_rx,
            frame_tx,
            render_thread: Mutex::new(Some(render_thread)),
        })
    }

    pub fn adapter_info(&self) -> &AdapterInfo {
        &self.adapter_info
    }

    pub fn mailbox(&self) -> Arc<VideoMailbox> {
        self.mailbox.clone()
    }

    pub fn frame_wakeup_rx(&self) -> async_channel::Receiver<()> {
        self.frame_rx.clone()
    }

    /// Signals the render thread to call `mpv_render_context_report_swap()` immediately after
    /// GPUI's `swap_chain.Present()` has returned.
    pub fn notify_presented(&self) {
        self.swap_pending.store(true, Ordering::Release);
        self.signal.notify();
    }

    pub fn load_file(&self, path: &Path) -> Result<()> {
        self.mpv.command(&["loadfile", &path.to_string_lossy()])
    }

    pub fn toggle_pause(&self) -> Result<()> {
        self.mpv.command(&["cycle", "pause"])
    }

    pub fn seek_relative(&self, secs: f64) -> Result<()> {
        self.mpv
            .command(&["seek", &format!("{secs:.3}"), "relative"])
    }

    pub fn set_speed(&self, speed: f64) -> Result<()> {
        self.mpv
            .set_property_string("speed", &format!("{speed:.2}"))
    }

    pub fn apply_interpolation(&self, preset: InterpolationPreset) -> Result<()> {
        let p = preset.params();
        self.mpv
            .set_property_string("interpolation", p.interpolation)?;
        self.mpv.set_property_string("tscale", p.tscale)?;
        self.mpv.set_property_string("video-sync", p.video_sync)
    }

    pub fn set_display_fps(&self, hz: f64) -> Result<()> {
        self.mpv
            .set_property_string("display-fps-override", &format!("{hz:.2}"))
    }

    pub fn apply_hdr_tone_mapping(&self, preset: HdrToneMappingPreset) -> Result<()> {
        self.mpv
            .set_property_string("tone-mapping", preset.mpv_value())
    }

    pub fn apply_upscaler(&self, preset: &UpscalerPreset, shaders_dir: &Path) -> Result<()> {
        let list = preset
            .relative_shader_paths()
            .into_iter()
            .map(|rel| shaders_dir.join(rel).to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";");
        self.mpv.set_property_string("glsl-shaders", &list)
    }

    pub fn screenshot_to_file(&self, path: &Path, include_subtitles: bool) -> Result<()> {
        self.mpv.screenshot_to_file(path, include_subtitles)
    }

    pub fn resize_mailbox(
        &self,
        consumer_dev: &ID3D11Device,
        w: u32,
        h: u32,
        drop_old_immediately: bool,
    ) -> Result<u64> {
        let gen_id =
            self.mailbox
                .rebuild(&self.mpv_dev, consumer_dev, w, h, drop_old_immediately)?;
        self.signal.notify();
        Ok(gen_id)
    }

    pub fn playback_time(&self) -> Option<f64> {
        self.mpv.get_property_f64("playback-time")
    }

    pub fn duration(&self) -> Option<f64> {
        self.mpv.get_property_f64("duration")
    }

    pub fn hwdec_current(&self) -> Option<String> {
        self.mpv.get_property_string("hwdec-current")
    }

    pub fn mailbox_stats(&self) -> MailboxStats {
        self.mailbox.stats()
    }

    pub fn api(&self) -> &Arc<MpvApi> {
        &self.api
    }

    pub fn shutdown(&self) {
        self.stop_flag.store(true, Ordering::Release);
        self.signal.notify();
        self.frame_tx.close();
        self.mailbox.shutdown_consumer();
        if let Some(handle) = self.render_thread.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MpvEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_render_thread(
    api: Arc<MpvApi>,
    mpv: Arc<MpvHandle>,
    mpv_dev: ID3D11Device,
    mpv_ctx: ID3D11DeviceContext,
    mailbox: Arc<VideoMailbox>,
    signal: Arc<RenderSignal>,
    swap_pending: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    frame_tx: async_channel::Sender<()>,
) -> Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("loom-mpv-d3d11-render".to_string())
        .spawn(move || {
            let Ok(mpv_render) = MpvRenderContext::create_d3d11_gpu_next(
                api,
                &mpv,
                mpv_dev.as_raw(),
                MPV_RENDER_RENDERER_GPU_NEXT,
            ) else {
                return;
            };
            unsafe {
                mpv_render.set_update_callback(
                    Some(on_mpv_update_callback),
                    Arc::as_ptr(&signal) as *mut std::ffi::c_void,
                );
            }

            while !stop_flag.load(Ordering::Acquire) {
                if swap_pending.swap(false, Ordering::AcqRel) {
                    mpv_render.report_swap();
                }

                let should_check = {
                    let mut p = signal.pending.lock().unwrap();
                    if !*p && !stop_flag.load(Ordering::Acquire) {
                        let (guard, _) = signal
                            .cvar
                            .wait_timeout(p, Duration::from_millis(5))
                            .unwrap();
                        p = guard;
                    }
                    let v = *p;
                    *p = false;
                    v
                };

                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                if swap_pending.swap(false, Ordering::AcqRel) {
                    mpv_render.report_swap();
                }

                if should_check {
                    let flags = mpv_render.update();
                    if (flags & 1) != 0
                        && let Some((gen_id, slot_idx, acq_key, tex, km)) = mailbox.begin_write()
                    {
                        match acquire_keyed_mutex_strict(&km, acq_key, 16) {
                            KeyedMutexAcquire::Acquired => {
                                let rendered = mpv_render.render_d3d11(tex.as_raw(), false).is_ok();
                                unsafe {
                                    mpv_ctx.Flush();
                                    let _ = km.ReleaseSync(1);
                                }
                                mailbox.finish_write(gen_id, slot_idx, rendered, false, false);
                                if rendered {
                                    let _ = frame_tx.try_send(());
                                }
                            }
                            KeyedMutexAcquire::Timeout => {
                                mailbox.finish_write(gen_id, slot_idx, false, true, false);
                            }
                            KeyedMutexAcquire::Abandoned => {
                                mailbox.finish_write(gen_id, slot_idx, false, false, true);
                            }
                            KeyedMutexAcquire::Error(_) => {
                                mailbox.finish_write(gen_id, slot_idx, false, false, false);
                            }
                        }
                    }
                }
            }

            unsafe {
                mpv_render.set_update_callback(None, std::ptr::null_mut());
            }
            drop(mpv_render);
        })
        .context("Spawning loom-mpv-d3d11-render thread")
}
