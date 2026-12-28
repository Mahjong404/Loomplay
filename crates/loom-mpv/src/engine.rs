//! Dedicated `libmpv` D3D11 `gpu-next` playback & render engine with Condvar-driven
//! producer thread, `gpu-shader-cache-dir`, coalesced dynamic resize, full `Device Lost`
//! cross-generation recovery, mode-aware `BLOCK_FOR_TARGET_TIME`, and post-`Present()` `report_swap()`.

use crate::dxgi::{
    AdapterInfo, KeyedMutexAcquire, acquire_keyed_mutex_strict, create_d3d11_on_adapter,
    create_factory, find_adapter_by_luid,
};
use crate::mailbox::{MailboxStats, VideoMailbox, WriteFinish};
use crate::mpv_ffi::{MPV_RENDER_RENDERER_GPU_NEXT, MpvApi, MpvHandle, MpvRenderContext};
use anyhow::{Context, Result};
use loom_player_core::presets::{HdrToneMappingPreset, InterpolationPreset, UpscalerPreset};
use serde::Deserialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};
use windows::core::Interface;

enum RenderCommand {
    Resize {
        consumer_dev: ID3D11Device,
        consumer_device_gen: u64,
        width: u32,
        height: u32,
    },
    RecoverDevice {
        consumer_dev: ID3D11Device,
        consumer_device_gen: u64,
    },
}

// SAFETY: `ID3D11Device` is thread-safe (COM free-threaded agile device object in D3D11).
unsafe impl Send for RenderCommand {}

struct RenderSignal {
    pending: Mutex<bool>,
    commands: Mutex<VecDeque<RenderCommand>>,
    cvar: Condvar,
}

impl RenderSignal {
    fn new() -> Self {
        Self {
            pending: Mutex::new(true),
            commands: Mutex::new(VecDeque::new()),
            cvar: Condvar::new(),
        }
    }

    fn notify(&self) {
        let mut p = self.pending.lock().unwrap();
        *p = true;
        self.cvar.notify_one();
    }

    fn push_command(&self, cmd: RenderCommand) {
        self.commands.lock().unwrap().push_back(cmd);
        self.notify();
    }

    fn pop_command(&self) -> Option<RenderCommand> {
        self.commands.lock().unwrap().pop_front()
    }
}

unsafe extern "C" fn on_mpv_update_callback(ctx: *mut std::ffi::c_void) {
    let sig = unsafe { &*(ctx as *const RenderSignal) };
    sig.notify();
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct MediaTrack {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub external: bool,
}

/// Result of applying an upscaler preset against on-disk `.glsl` files and mpv `glsl-shaders`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpscalerApplyOutcome {
    Off,
    Loaded { resolved_paths: Vec<PathBuf> },
    MissingFiles { missing: Vec<String> },
}

#[derive(Debug, Clone)]
pub struct MpvEngineConfig {
    pub dll_path: PathBuf,
    pub data_root: PathBuf,
    pub initial_video_size: [u32; 2],
    pub adapter_luid: (u32, i32),
    pub hwdec: String,
    pub audio_enabled: bool,
    pub shader_cache_enabled: bool,
    pub allow_user_mpv_conf: bool,
    pub log_file: Option<PathBuf>,
}

pub struct MpvEngine {
    api: Arc<MpvApi>,
    mpv: Arc<MpvHandle>,
    adapter_info: AdapterInfo,
    audio_enabled: bool,
    mailbox: Arc<VideoMailbox>,
    signal: Arc<RenderSignal>,
    swap_pending: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    block_for_target_time: Arc<AtomicBool>,
    recoveries_completed: Arc<AtomicU64>,
    recoveries_failed: Arc<AtomicU64>,
    resizes_completed: Arc<AtomicU64>,
    rendered_frames: Arc<AtomicU64>,
    last_display_fps_millihz: AtomicU64,
    frame_rx: async_channel::Receiver<()>,
    frame_tx: async_channel::Sender<()>,
    render_thread: Mutex<Option<JoinHandle<()>>>,
}

impl MpvEngine {
    pub fn start(
        config: MpvEngineConfig,
        consumer_dev: &ID3D11Device,
        consumer_device_gen: u64,
    ) -> Result<Self> {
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
        // Optional isolated `<data_root>/mpv.conf` passthrough applied BEFORE locking safety options.
        let user_mpv_conf = config.data_root.join("mpv.conf");
        if config.allow_user_mpv_conf && user_mpv_conf.is_file() {
            let _ = mpv.set_option_string("include", &user_mpv_conf.to_string_lossy());
        }
        mpv.set_option_string("load-scripts", "no")?;
        mpv.set_option_string("osc", "no")?;
        mpv.set_option_string("osd-bar", "no")?;
        mpv.set_option_string("osd-level", "0")?;
        mpv.set_option_string("idle", "yes")?;
        mpv.set_option_string("keep-open", "yes")?;
        mpv.set_option_string("vo", "libmpv")?;
        mpv.set_option_string("hwdec", &config.hwdec)?;
        mpv.set_option_string("target-colorspace-hint", "no")?;
        if config.shader_cache_enabled {
            mpv.set_option_string("gpu-shader-cache", "yes")?;
            mpv.set_option_string("gpu-shader-cache-dir", &shader_cache_dir.to_string_lossy())?;
        } else {
            mpv.set_option_string("gpu-shader-cache", "no")?;
        }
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
            consumer_device_gen,
            config.initial_video_size[0],
            config.initial_video_size[1],
        )?);
        let signal = Arc::new(RenderSignal::new());
        let swap_pending = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        // Default mode is `video-sync=audio`: enable `BLOCK_FOR_TARGET_TIME = 1` when audio is
        // enabled so A/V timing obeys mpv's render.h contract (3-slot mailbox prevents consumer stalls).
        let block_for_target_time = Arc::new(AtomicBool::new(config.audio_enabled));
        let recoveries_completed = Arc::new(AtomicU64::new(0));
        let recoveries_failed = Arc::new(AtomicU64::new(0));
        let resizes_completed = Arc::new(AtomicU64::new(0));
        let rendered_frames = Arc::new(AtomicU64::new(0));
        let (frame_tx, frame_rx) = async_channel::bounded::<()>(1);

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<()>>(1);
        let render_thread = spawn_render_thread(
            api.clone(),
            mpv.clone(),
            config.adapter_luid,
            mpv_dev,
            mpv_ctx,
            mailbox.clone(),
            signal.clone(),
            swap_pending.clone(),
            stop_flag.clone(),
            block_for_target_time.clone(),
            recoveries_completed.clone(),
            recoveries_failed.clone(),
            resizes_completed.clone(),
            rendered_frames.clone(),
            frame_tx.clone(),
            ready_tx,
        )?;
        ready_rx
            .recv()
            .context("mpv render thread exited before creating render context")??;

        Ok(Self {
            api,
            mpv,
            adapter_info,
            audio_enabled: config.audio_enabled,
            mailbox,
            signal,
            swap_pending,
            stop_flag,
            block_for_target_time,
            recoveries_completed,
            recoveries_failed,
            resizes_completed,
            rendered_frames,
            last_display_fps_millihz: AtomicU64::new(0),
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
        self.load_file_at(path, None)
    }

    /// Loads `path`, passing `start=<secs>` directly to mpv's `loadfile` options when resuming
    /// so resume never races against asynchronous file loading.
    pub fn load_file_at(&self, path: &Path, start_secs: Option<f64>) -> Result<()> {
        let path_str = path.to_string_lossy();
        if let Some(pos) = start_secs.filter(|&s| s > 0.5) {
            let opts = format!("start={pos:.3}");
            self.mpv
                .command(&["loadfile", &path_str, "replace", "-1", &opts])
        } else {
            self.mpv.command(&["loadfile", &path_str, "replace"])
        }
    }

    pub fn active_path(&self) -> Option<String> {
        self.mpv
            .get_property_string("path")
            .filter(|s| !s.is_empty())
    }

    pub fn eof_reached(&self) -> bool {
        self.mpv
            .get_property_string("eof-reached")
            .is_some_and(|v| v == "yes")
    }

    pub fn add_subtitle_file(&self, path: &Path) -> Result<()> {
        self.mpv
            .command(&["sub-add", &path.to_string_lossy(), "select"])
    }

    pub fn current_media_title(&self) -> Option<String> {
        self.mpv
            .get_property_string("media-title")
            .filter(|s| !s.is_empty())
    }

    pub fn set_loop_file(&self, infinite: bool) -> Result<()> {
        self.mpv
            .set_property_string("loop-file", if infinite { "inf" } else { "no" })
    }

    pub fn toggle_pause(&self) -> Result<()> {
        self.mpv.command(&["cycle", "pause"])
    }

    pub fn set_paused(&self, paused: bool) -> Result<()> {
        self.mpv
            .set_property_string("pause", if paused { "yes" } else { "no" })
    }

    pub fn toggle_mute(&self) -> Result<()> {
        self.mpv.command(&["cycle", "mute"])
    }

    pub fn seek_relative(&self, secs: f64) -> Result<()> {
        self.mpv
            .command(&["seek", &format!("{secs:.3}"), "relative"])
    }

    pub fn seek_absolute(&self, secs: f64) -> Result<()> {
        self.mpv
            .command(&["seek", &format!("{:.3}", secs.max(0.0)), "absolute"])
    }

    pub fn frame_step(&self) -> Result<()> {
        self.mpv.command(&["frame-step"])
    }

    pub fn frame_back_step(&self) -> Result<()> {
        self.mpv.command(&["frame-back-step"])
    }

    pub fn set_volume(&self, volume_pct: f64) -> Result<()> {
        let clamped = loom_player_core::playback::clamp_volume(volume_pct);
        self.mpv
            .set_property_string("volume", &format!("{clamped:.0}"))
    }

    pub fn adjust_volume(&self, delta_pct: f64) -> Result<f64> {
        let next = loom_player_core::playback::clamp_volume(self.volume() + delta_pct);
        self.set_volume(next)?;
        Ok(next)
    }

    pub fn volume(&self) -> f64 {
        self.mpv.get_property_f64("volume").unwrap_or(100.0)
    }

    pub fn is_muted(&self) -> bool {
        self.mpv
            .get_property_string("mute")
            .is_some_and(|v| v == "yes")
    }

    pub fn speed(&self) -> f64 {
        self.mpv.get_property_f64("speed").unwrap_or(1.0)
    }

    pub fn set_speed(&self, speed: f64) -> Result<()> {
        let clamped = loom_player_core::playback::clamp_speed(speed);
        self.mpv
            .set_property_string("speed", &format!("{clamped:.2}"))
    }

    pub fn apply_interpolation(&self, preset: InterpolationPreset) -> Result<()> {
        let p = preset.params();
        let should_block = self.audio_enabled && p.video_sync == "audio";
        self.block_for_target_time
            .store(should_block, Ordering::Release);
        self.mpv
            .set_property_string("interpolation", p.interpolation)?;
        self.mpv.set_property_string("tscale", p.tscale)?;
        self.mpv.set_property_string("video-sync", p.video_sync)
    }

    pub fn set_display_fps(&self, hz: f64) -> Result<()> {
        self.last_display_fps_millihz
            .store((hz * 1000.0).round() as u64, Ordering::Release);
        self.mpv
            .set_property_string("display-fps-override", &format!("{hz:.2}"))
    }

    /// Dynamically updates `display-fps-override` only when the current monitor refresh rate
    /// actually changed (e.g. after dragging across a 200Hz primary and 60Hz secondary screen).
    pub fn sync_display_fps(&self, hz: f64) -> Result<bool> {
        let mhz = (hz * 1000.0).round() as u64;
        if mhz == 0 || self.last_display_fps_millihz.load(Ordering::Acquire) == mhz {
            return Ok(false);
        }
        self.set_display_fps(hz)?;
        Ok(true)
    }

    pub fn apply_hdr_tone_mapping(&self, preset: HdrToneMappingPreset) -> Result<()> {
        self.mpv
            .set_property_string("tone-mapping", preset.mpv_value())
    }

    /// Resolves required `.glsl` files across `shader_dirs`, refusing to silently claim success
    /// when shader files are absent on disk.
    pub fn apply_upscaler(
        &self,
        preset: &UpscalerPreset,
        shader_dirs: &[PathBuf],
    ) -> Result<UpscalerApplyOutcome> {
        let rel_paths = preset.relative_shader_paths();
        if rel_paths.is_empty() {
            self.mpv.set_property_string("glsl-shaders", "")?;
            return Ok(UpscalerApplyOutcome::Off);
        }

        let mut resolved = Vec::with_capacity(rel_paths.len());
        let mut missing = Vec::new();
        for rel in rel_paths {
            let p = Path::new(&rel);
            if p.is_absolute() {
                if p.is_file() {
                    resolved.push(p.to_path_buf());
                } else {
                    missing.push(rel);
                }
            } else if let Some(found) = shader_dirs
                .iter()
                .map(|d| d.join(&rel))
                .find(|c| c.is_file())
            {
                resolved.push(found);
            } else {
                missing.push(rel);
            }
        }

        if !missing.is_empty() {
            let _ = self.mpv.set_property_string("glsl-shaders", "");
            return Ok(UpscalerApplyOutcome::MissingFiles { missing });
        }

        let joined = resolved
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";");
        self.mpv.set_property_string("glsl-shaders", &joined)?;
        Ok(UpscalerApplyOutcome::Loaded {
            resolved_paths: resolved,
        })
    }

    pub fn screenshot_to_file(&self, path: &Path, include_subtitles: bool) -> Result<()> {
        self.mpv.screenshot_to_file(path, include_subtitles)
    }

    /// Updates the conflict-free `osd-overlay` danmaku layer (`id = 1`, `1920x1080` logical grid).
    /// Never modifies `sid` or `secondary-sid`.
    pub fn set_danmaku_overlay(&self, ass_events: &str) -> Result<()> {
        self.mpv.set_osd_overlay(1, 1920, 1080, ass_events)
    }

    pub fn track_list(&self) -> Vec<MediaTrack> {
        self.mpv
            .get_property_string("track-list")
            .and_then(|json| serde_json::from_str::<Vec<MediaTrack>>(&json).ok())
            .unwrap_or_default()
    }

    pub fn set_audio_track(&self, id: Option<i64>) -> Result<()> {
        let val = id.map_or_else(|| "no".to_string(), |v| v.to_string());
        self.mpv.set_property_string("aid", &val)
    }

    pub fn set_primary_sub(&self, id: Option<i64>) -> Result<()> {
        let val = id.map_or_else(|| "no".to_string(), |v| v.to_string());
        self.mpv.set_property_string("sid", &val)
    }

    pub fn set_secondary_sub(&self, id: Option<i64>) -> Result<()> {
        let val = id.map_or_else(|| "no".to_string(), |v| v.to_string());
        self.mpv.set_property_string("secondary-sid", &val)
    }

    pub fn primary_sub_id(&self) -> Option<i64> {
        self.mpv.get_property_i64("sid")
    }

    pub fn secondary_sub_id(&self) -> Option<i64> {
        self.mpv.get_property_i64("secondary-sid")
    }

    pub fn audio_track_id(&self) -> Option<i64> {
        self.mpv.get_property_i64("aid")
    }

    pub fn adjust_sub_delay(&self, delta_secs: f64) -> Result<f64> {
        let cur = self.mpv.get_property_f64("sub-delay").unwrap_or(0.0);
        let next = ((cur + delta_secs) * 10.0).round() / 10.0;
        self.mpv
            .set_property_string("sub-delay", &format!("{next:.1}"))?;
        Ok(next)
    }

    pub fn set_color_eq(
        &self,
        brightness: i32,
        contrast: i32,
        saturation: i32,
        gamma: i32,
    ) -> Result<()> {
        self.mpv
            .set_property_string("brightness", &brightness.clamp(-100, 100).to_string())?;
        self.mpv
            .set_property_string("contrast", &contrast.clamp(-100, 100).to_string())?;
        self.mpv
            .set_property_string("saturation", &saturation.clamp(-100, 100).to_string())?;
        self.mpv
            .set_property_string("gamma", &gamma.clamp(-100, 100).to_string())
    }

    pub fn video_source_size(&self) -> Option<(u32, u32)> {
        let w = self.mpv.get_property_i64("video-params/w")?;
        let h = self.mpv.get_property_i64("video-params/h")?;
        if w > 0 && h > 0 {
            Some((w as u32, h as u32))
        } else {
            None
        }
    }

    /// Queues a non-blocking resize of the 3-slot mailbox on the render thread.
    /// Consecutive queued resizes coalesce to the latest size, preserving the last valid
    /// `Displayed` frame across A -> B -> C resizes and forcing a render even while paused.
    pub fn request_resize(
        &self,
        consumer_dev: ID3D11Device,
        consumer_device_gen: u64,
        width: u32,
        height: u32,
    ) {
        self.signal.push_command(RenderCommand::Resize {
            consumer_dev,
            consumer_device_gen,
            width: width.max(2),
            height: height.max(2),
        });
    }

    /// Synchronously fences off old-device SRVs and triggers full producer-side `Device Lost`
    /// recovery on the render thread. `recoveries_completed()` only increments after the first
    /// real frame renders and publishes on the rebuilt device generation.
    pub fn recover_device_lost(&self, consumer_dev: ID3D11Device, consumer_device_gen: u64) {
        self.mailbox.begin_recovery();
        self.signal.push_command(RenderCommand::RecoverDevice {
            consumer_dev,
            consumer_device_gen,
        });
    }

    pub fn recoveries_completed(&self) -> u64 {
        self.recoveries_completed.load(Ordering::Acquire)
    }

    pub fn recoveries_failed(&self) -> u64 {
        self.recoveries_failed.load(Ordering::Acquire)
    }

    pub fn resizes_completed(&self) -> u64 {
        self.resizes_completed.load(Ordering::Acquire)
    }

    pub fn rendered_frames(&self) -> u64 {
        self.rendered_frames.load(Ordering::Acquire)
    }

    pub fn playback_time(&self) -> Option<f64> {
        self.mpv.get_property_f64("playback-time")
    }

    pub fn duration(&self) -> Option<f64> {
        self.mpv.get_property_f64("duration")
    }

    pub fn is_paused(&self) -> bool {
        self.mpv
            .get_property_string("pause")
            .is_some_and(|v| v == "yes")
    }

    pub fn hwdec_current(&self) -> Option<String> {
        self.mpv.get_property_string("hwdec-current")
    }

    pub fn frame_drop_count(&self) -> i64 {
        self.mpv.get_property_i64("frame-drop-count").unwrap_or(0)
    }

    pub fn vo_delayed_frame_count(&self) -> i64 {
        self.mpv
            .get_property_i64("vo-delayed-frame-count")
            .unwrap_or(0)
    }

    pub fn estimated_vf_fps(&self) -> Option<f64> {
        self.mpv.get_property_f64("estimated-vf-fps")
    }

    pub fn estimated_display_fps(&self) -> Option<f64> {
        self.mpv.get_property_f64("estimated-display-fps")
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
    adapter_luid: (u32, i32),
    mut mpv_dev: ID3D11Device,
    mut mpv_ctx: ID3D11DeviceContext,
    mailbox: Arc<VideoMailbox>,
    signal: Arc<RenderSignal>,
    swap_pending: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    block_for_target_time: Arc<AtomicBool>,
    recoveries_completed: Arc<AtomicU64>,
    recoveries_failed: Arc<AtomicU64>,
    resizes_completed: Arc<AtomicU64>,
    rendered_frames: Arc<AtomicU64>,
    frame_tx: async_channel::Sender<()>,
    ready_tx: std::sync::mpsc::SyncSender<Result<()>>,
) -> Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("loom-mpv-d3d11-render".to_string())
        .spawn(move || {
            let create_render_ctx = |dev: &ID3D11Device| -> Result<MpvRenderContext> {
                let ctx = MpvRenderContext::create_d3d11_gpu_next(
                    api.clone(),
                    &mpv,
                    dev.as_raw(),
                    MPV_RENDER_RENDERER_GPU_NEXT,
                )?;
                unsafe {
                    ctx.set_update_callback(
                        Some(on_mpv_update_callback),
                        Arc::as_ptr(&signal) as *mut std::ffi::c_void,
                    );
                }
                Ok(ctx)
            };

            let mut mpv_render = match create_render_ctx(&mpv_dev) {
                Ok(ctx) => {
                    let _ = ready_tx.send(Ok(()));
                    ctx
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                    return;
                }
            };

            let mut awaiting_recovery_frame = false;

            while !stop_flag.load(Ordering::Acquire) {
                if swap_pending.swap(false, Ordering::AcqRel) {
                    mpv_render.report_swap();
                }

                let mut force_render = false;
                let mut pending_resize: Option<(ID3D11Device, u64, u32, u32)> = None;
                let mut pending_recover: Option<(ID3D11Device, u64)> = None;

                // Drain and coalesce queued commands so rapid continuous resizes (A -> B -> C)
                // jump straight to the latest size, and Device Lost supersedes stale resizes.
                while let Some(cmd) = signal.pop_command() {
                    match cmd {
                        RenderCommand::Resize {
                            consumer_dev,
                            consumer_device_gen,
                            width,
                            height,
                        } => {
                            pending_resize =
                                Some((consumer_dev, consumer_device_gen, width, height));
                        }
                        RenderCommand::RecoverDevice {
                            consumer_dev,
                            consumer_device_gen,
                        } => {
                            pending_recover = Some((consumer_dev, consumer_device_gen));
                            pending_resize = None;
                        }
                    }
                }

                if let Some((consumer_dev, consumer_device_gen)) = pending_recover {
                    // Snapshot playback state BEFORE destroying the old render context,
                    // because `mpv_render_context_free` closes the active `vo/libmpv` stream.
                    let saved_path = mpv.get_property_string("path").filter(|p| !p.is_empty());
                    let saved_pos = mpv.get_property_f64("playback-time").unwrap_or(0.0);
                    let saved_paused = mpv.get_property_string("pause").is_some_and(|v| v == "yes");

                    unsafe {
                        mpv_render.set_update_callback(None, std::ptr::null_mut());
                    }
                    drop(mpv_render);

                    let recover_step = (|| -> Result<MpvRenderContext> {
                        let factory = create_factory()?;
                        let (_, adapter) =
                            find_adapter_by_luid(&factory, adapter_luid.0, adapter_luid.1)?;
                        let (new_dev, new_ctx) = create_d3d11_on_adapter(&adapter)?;
                        let sz = mailbox.stats().size;
                        mailbox.rebuild(
                            &new_dev,
                            &consumer_dev,
                            consumer_device_gen,
                            sz[0],
                            sz[1],
                            true,
                            true,
                        )?;
                        let next_ctx = create_render_ctx(&new_dev)?;
                        mpv_dev = new_dev;
                        mpv_ctx = new_ctx;
                        if let Some(active_path) = saved_path {
                            let opts = format!("start={saved_pos:.3}");
                            mpv.command(&["loadfile", &active_path, "replace", "-1", &opts])?;
                            if saved_paused {
                                mpv.set_property_string("pause", "yes")?;
                            }
                        }
                        Ok(next_ctx)
                    })();

                    match recover_step {
                        Ok(next_ctx) => {
                            mpv_render = next_ctx;
                            awaiting_recovery_frame = true;
                            force_render = true;
                        }
                        Err(err) => {
                            recoveries_failed.fetch_add(1, Ordering::AcqRel);
                            mailbox.mark_recovery_failed(format!("{err:#}"));
                            return;
                        }
                    }
                }

                if let Some((consumer_dev, consumer_device_gen, width, height)) = pending_resize
                    && let Ok(Some(_)) = mailbox.rebuild(
                        &mpv_dev,
                        &consumer_dev,
                        consumer_device_gen,
                        width,
                        height,
                        false,
                        false,
                    )
                {
                    resizes_completed.fetch_add(1, Ordering::AcqRel);
                    force_render = true;
                }

                let should_check = if force_render {
                    true
                } else {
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
                    if (force_render || (flags & 1) != 0)
                        && let Some((gen_id, slot_idx, acq_key, tex, km)) = mailbox.begin_write()
                    {
                        match acquire_keyed_mutex_strict(&km, acq_key, 16) {
                            KeyedMutexAcquire::Acquired => {
                                let should_block = block_for_target_time.load(Ordering::Acquire);
                                let rendered =
                                    mpv_render.render_d3d11(tex.as_raw(), should_block).is_ok();
                                let (outcome, need_recovery) = if rendered {
                                    let release_ok = unsafe {
                                        mpv_ctx.Flush();
                                        km.ReleaseSync(1).is_ok()
                                    };
                                    if release_ok {
                                        (WriteFinish::Published, false)
                                    } else {
                                        (WriteFinish::Broken, true)
                                    }
                                } else {
                                    // Render failed while producer holds mutex: release back to key 0!
                                    let release_ok = unsafe { km.ReleaseSync(0).is_ok() };
                                    if release_ok {
                                        (WriteFinish::ReturnedFree, false)
                                    } else {
                                        (WriteFinish::Broken, true)
                                    }
                                };
                                mailbox.finish_write(gen_id, slot_idx, outcome, false, false);
                                if need_recovery {
                                    mailbox.mark_abandoned_needs_recovery();
                                    let _ = frame_tx.try_send(());
                                }
                                if outcome == WriteFinish::Published {
                                    rendered_frames.fetch_add(1, Ordering::AcqRel);
                                    if awaiting_recovery_frame {
                                        awaiting_recovery_frame = false;
                                        recoveries_completed.fetch_add(1, Ordering::AcqRel);
                                    }
                                    let _ = frame_tx.try_send(());
                                }
                            }
                            KeyedMutexAcquire::Timeout => {
                                // Never reset a reclaimed Published slot (key 1) to Free!
                                let outcome = if acq_key == 1 {
                                    WriteFinish::RestorePublished
                                } else {
                                    WriteFinish::ReturnedFree
                                };
                                mailbox.finish_write(gen_id, slot_idx, outcome, true, false);
                            }
                            KeyedMutexAcquire::Abandoned => {
                                mailbox.finish_write(
                                    gen_id,
                                    slot_idx,
                                    WriteFinish::Broken,
                                    false,
                                    true,
                                );
                                mailbox.mark_abandoned_needs_recovery();
                                let _ = frame_tx.try_send(());
                            }
                            KeyedMutexAcquire::Error(_) => {
                                mailbox.finish_write(
                                    gen_id,
                                    slot_idx,
                                    WriteFinish::Broken,
                                    false,
                                    false,
                                );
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
