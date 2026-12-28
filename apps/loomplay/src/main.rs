//! Loomplay Windows x64 desktop entrypoint.
//!
//! Assembles the single GPUI window (`gpui_renderer_d3d11` consumer) with the headless
//! `loom-mpv` producer over same-LUID D3D11 3-slot Mailbox shared textures.

mod verify;

use anyhow::{Context, Result, bail};
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use gpui_platform_windows::WindowsPlatform;
use gpui_renderer_d3d11::video_layer::{self, AcquireFrameFn, OnPresentedFn};
use loom_mpv::dxgi::{create_factory, select_adapter};
use loom_mpv::engine::{MpvEngine, MpvEngineConfig};
use loom_mpv::window_win32::{
    SavedWindowRect, apply_mini_ontop, monitor_refresh_hz, pick_folder_dialog,
    pick_video_file_dialog,
};
use loom_player_core::playback::PlaybackSnapshot;
use loom_player_core::playlist::{
    ExternalFileKind, classify_external_file, is_supported_video, scan_directory_episodes,
};
use loom_player_core::presets::{GpuPreference, InterpolationPreset, UpscalerPreset};
use loom_player_core::view_state::ViewState;
use loom_player_ui::shell::{
    OnCommandFn, OnVideoResizeFn, PlayerCommand, PlayerShellConfig, PlayerShellView,
};
use loom_player_ui::tokens::ThemeMode;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use verify::{VerifyConfig, run_verification};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::core::PCWSTR;

#[derive(Clone, Debug)]
struct LaunchArgs {
    media_path: Option<PathBuf>,
    adapter_substr: Option<String>,
    gpu_preference: GpuPreference,
    fullscreen: bool,
    blur_enabled: bool,
    audio_enabled: bool,
    shader_cache_enabled: bool,
    interpolation: InterpolationPreset,
    display_fps_override: Option<f64>,
    upscaler: UpscalerPreset,
    shaders_dir: Option<PathBuf>,
    hwdec: String,
    dll_path: Option<PathBuf>,
    data_root: Option<PathBuf>,
    verify_mode: Option<String>,
    verify_secs: f64,
    verify_switches: u32,
    verify_out: Option<PathBuf>,
}

impl LaunchArgs {
    fn parse() -> Self {
        let mut args = Self {
            media_path: None,
            adapter_substr: None,
            gpu_preference: GpuPreference::Auto,
            fullscreen: false,
            blur_enabled: true,
            audio_enabled: true,
            shader_cache_enabled: true,
            interpolation: InterpolationPreset::Off,
            display_fps_override: None,
            upscaler: UpscalerPreset::None,
            shaders_dir: None,
            hwdec: "auto-safe".to_string(),
            dll_path: None,
            data_root: None,
            verify_mode: None,
            verify_secs: 6.0,
            verify_switches: 0,
            verify_out: None,
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--adapter" => args.adapter_substr = it.next(),
                "--gpu" => {
                    if let Some(val) = it.next() {
                        args.gpu_preference = match val.to_ascii_lowercase().as_str() {
                            "discrete" | "dgpu" => GpuPreference::Discrete,
                            "integrated" | "igpu" => GpuPreference::Integrated,
                            _ => GpuPreference::Auto,
                        };
                    }
                }
                "--fullscreen" => args.fullscreen = true,
                "--blur" => {
                    args.blur_enabled =
                        !matches!(it.next().as_deref(), Some("off" | "0" | "false"));
                }
                "--audio" => {
                    args.audio_enabled =
                        !matches!(it.next().as_deref(), Some("off" | "0" | "false"));
                }
                "--shader-cache" => {
                    args.shader_cache_enabled =
                        !matches!(it.next().as_deref(), Some("off" | "0" | "false"));
                }
                "--interp" => {
                    if let Some(val) = it.next() {
                        args.interpolation = match val.to_ascii_lowercase().as_str() {
                            "film" => InterpolationPreset::Film,
                            "anime" => InterpolationPreset::Anime,
                            "linear" => InterpolationPreset::SmoothLinear,
                            _ => InterpolationPreset::Off,
                        };
                    }
                }
                "--display-fps" => {
                    args.display_fps_override = it.next().and_then(|s| s.parse().ok());
                }
                "--upscaler" => {
                    if let Some(val) = it.next() {
                        args.upscaler = match val.to_ascii_lowercase().as_str() {
                            "anime-light" => UpscalerPreset::AnimeLight,
                            "anime-high" => UpscalerPreset::AnimeHigh,
                            "artcnn" => UpscalerPreset::ArtCnn,
                            "cunny" => UpscalerPreset::CuNny,
                            "fsrcnnx" => UpscalerPreset::Fsrcnnx,
                            _ => UpscalerPreset::None,
                        };
                    }
                }
                "--shaders-dir" => args.shaders_dir = it.next().map(PathBuf::from),
                "--hwdec" => {
                    if let Some(val) = it.next() {
                        args.hwdec = val;
                    }
                }
                "--dll" => args.dll_path = it.next().map(PathBuf::from),
                "--root" => args.data_root = it.next().map(PathBuf::from),
                "--verify-phase1" => args.verify_mode = it.next(),
                "--secs" => {
                    if let Some(v) = it.next().and_then(|s| s.parse().ok()) {
                        args.verify_secs = v;
                    }
                }
                "--switches" => {
                    if let Some(v) = it.next().and_then(|s| s.parse().ok()) {
                        args.verify_switches = v;
                    }
                }
                "--out" => args.verify_out = it.next().map(PathBuf::from),
                other if !other.starts_with("--") && args.media_path.is_none() => {
                    args.media_path = Some(PathBuf::from(other));
                }
                _ => {}
            }
        }
        args
    }
}

/// Resolves Loomplay's strictly isolated data root (`--root` > `LOOMPLAY_ROOT` > `%APPDATA%\Loomplay`).
/// Never touches any existing user mpv installation.
fn resolve_data_root(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir;
    }
    if let Ok(env_root) = std::env::var("LOOMPLAY_ROOT")
        && !env_root.trim().is_empty()
    {
        return PathBuf::from(env_root);
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata).join("Loomplay");
    }
    PathBuf::from(".").join("loomplay-data")
}

fn resolve_libmpv_dll(explicit: Option<PathBuf>) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit {
        candidates.push(p);
    }
    if let Ok(env_dll) = std::env::var("LOOMPLAY_MPV_DLL")
        && !env_dll.trim().is_empty()
    {
        candidates.push(PathBuf::from(env_dll));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("libmpv-2.dll"));
    }
    candidates.push(PathBuf::from("vendor").join("mpv-dev").join("libmpv-2.dll"));

    for path in &candidates {
        if path.is_file() {
            return Ok(path.clone());
        }
    }
    bail!(
        "Could not locate libmpv-2.dll. Place it in vendor/mpv-dev/libmpv-2.dll or pass --dll <path>."
    )
}

unsafe extern "system" fn crash_handler(info: *const EXCEPTION_POINTERS) -> i32 {
    unsafe {
        let rec = &*(*info).ExceptionRecord;
        let addr = rec.ExceptionAddress as usize;
        let code = rec.ExceptionCode.0 as u32;
        let mut hmod = HMODULE::default();
        let ok = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(addr as *const u16),
            &mut hmod,
        );
        let mut buf = [0u16; 260];
        let name = if ok.is_ok() {
            let n = GetModuleFileNameW(Some(hmod), &mut buf);
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            "<unknown>".to_string()
        };
        let off = addr.saturating_sub(hmod.0 as usize);
        eprintln!("[LOOMPLAY CRASH] code={code:#010x} addr={addr:#x} module={name} + {off:#x}");
        0
    }
}

fn main() -> Result<()> {
    unsafe {
        SetUnhandledExceptionFilter(Some(crash_handler));
    }

    let t_launch = Instant::now();
    let args = LaunchArgs::parse();
    let data_root = resolve_data_root(args.data_root.clone());
    let dll_path = resolve_libmpv_dll(args.dll_path.clone())?;
    let factory = create_factory()?;
    let (adapter_info, _adapter) = select_adapter(
        &factory,
        args.gpu_preference,
        args.adapter_substr.as_deref(),
    )?;

    video_layer::set_preferred_adapter_luid(adapter_info.luid_low, adapter_info.luid_high);
    video_layer::set_topmost_composition(false);

    let platform = Rc::new(WindowsPlatform::new(false).context("Initializing WindowsPlatform")?);
    let app = Application::with_platform(platform);

    let media_title = args
        .media_path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Loomplay".to_string());
    let adapter_name = adapter_info.name.clone();
    let adapter_luid = (adapter_info.luid_low, adapter_info.luid_high);

    app.run(move |cx: &mut App| {
        let initial_bounds = Bounds::centered(None, size(px(1280.0), px(720.0)), cx);
        let win_bounds = if args.fullscreen {
            WindowBounds::Fullscreen(initial_bounds)
        } else {
            WindowBounds::Windowed(initial_bounds)
        };

        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(win_bounds),
                window_decorations: Some(WindowDecorations::Client),
                window_background: WindowBackgroundAppearance::Transparent,
                titlebar: Some(TitlebarOptions {
                    title: Some(media_title.clone().into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let raw = window.window_handle().expect("window handle").as_raw();
                let hwnd_raw = match raw {
                    RawWindowHandle::Win32(h) => h.hwnd.get(),
                    _ => panic!("expected Win32 HWND"),
                };
                let (consumer_dev, _consumer_ctx, initial_device_gen) =
                    video_layer::get_window_device(hwnd_raw)
                        .or_else(|| video_layer::any_window_device().map(|(_, d, c, g)| (d, c, g)))
                        .expect("GPUI D3D11 device must be registered before view build");

                let vp = window.viewport_size();
                let scale = window.scale_factor();
                let init_w = ((f32::from(vp.width) * scale).round() as u32).max(2);
                let init_h = ((f32::from(vp.height) * scale).round() as u32).max(2);
                let log_path = data_root.join("logs").join("loomplay-mpv.log");

                let engine = Arc::new(
                    MpvEngine::start(
                        MpvEngineConfig {
                            dll_path,
                            data_root: data_root.clone(),
                            initial_video_size: [init_w, init_h],
                            adapter_luid,
                            hwdec: args.hwdec.clone(),
                            audio_enabled: args.audio_enabled,
                            shader_cache_enabled: args.shader_cache_enabled,
                            log_file: Some(log_path.clone()),
                        },
                        &consumer_dev,
                    )
                    .expect("Starting MpvEngine"),
                );

                let _ = engine.apply_interpolation(args.interpolation);
                if let Some(hz) = args.display_fps_override {
                    let _ = engine.set_display_fps(hz);
                }
                if args.upscaler != UpscalerPreset::None {
                    let shaders_dir = args
                        .shaders_dir
                        .clone()
                        .unwrap_or_else(|| data_root.join("shaders"));
                    let _ = engine.apply_upscaler(&args.upscaler, &shaders_dir);
                }
                if args.verify_mode.is_some() {
                    let _ = engine.set_loop_file(true);
                }

                if let Some(media) = &args.media_path
                    && let Err(err) = engine.load_file(media)
                {
                    eprintln!("[loomplay] failed to load {}: {err:#}", media.display());
                }

                let first_presented_us = Arc::new(AtomicU64::new(0));
                let observed_device_gen = Arc::new(AtomicU64::new(initial_device_gen));
                let engine_acquire = engine.clone();
                let gen_acquire = observed_device_gen.clone();
                let acquire_frame: AcquireFrameFn = Arc::new(move || {
                    if let Some((latest_dev, _, latest_gen)) =
                        video_layer::get_window_device(hwnd_raw)
                        && latest_gen != gen_acquire.load(Ordering::Acquire)
                    {
                        gen_acquire.store(latest_gen, Ordering::Release);
                        engine_acquire.recover_device_lost(latest_dev);
                    }
                    engine_acquire.mailbox().acquire_for_display()
                });

                let engine_pres = engine.clone();
                let first_pres_cb = first_presented_us.clone();
                let on_presented: OnPresentedFn = Arc::new(move |switched: bool| {
                    if switched {
                        let _ = first_pres_cb.compare_exchange(
                            0,
                            t_launch.elapsed().as_micros() as u64,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                        engine_pres.notify_presented();
                    }
                });

                let engine_resize = engine.clone();
                let on_video_resize: OnVideoResizeFn = Arc::new(move |w, h| {
                    if let Some((dev, _, _)) = video_layer::get_window_device(hwnd_raw) {
                        engine_resize.request_resize(dev, w, h);
                    }
                });

                let engine_cmd = engine.clone();
                let data_root_cmd = data_root.clone();
                let saved_mini_rect: Arc<Mutex<Option<SavedWindowRect>>> =
                    Arc::new(Mutex::new(None));
                let on_command: OnCommandFn = Arc::new(move |cmd| match cmd {
                    PlayerCommand::TogglePause => {
                        let _ = engine_cmd.toggle_pause();
                    }
                    PlayerCommand::SeekRelative(secs) => {
                        let _ = engine_cmd.seek_relative(secs);
                    }
                    PlayerCommand::SeekAbsolute(secs) => {
                        let _ = engine_cmd.seek_absolute(secs);
                    }
                    PlayerCommand::SetSpeed(spd) => {
                        let _ = engine_cmd.set_speed(spd);
                    }
                    PlayerCommand::AdjustVolume(delta) => {
                        let _ = engine_cmd.adjust_volume(delta);
                    }
                    PlayerCommand::SetVolume(vol) => {
                        let _ = engine_cmd.set_volume(vol);
                    }
                    PlayerCommand::ToggleMute => {
                        let _ = engine_cmd.toggle_mute();
                    }
                    PlayerCommand::FrameStep => {
                        let _ = engine_cmd.frame_step();
                    }
                    PlayerCommand::FrameBackStep => {
                        let _ = engine_cmd.frame_back_step();
                    }
                    PlayerCommand::Screenshot => {
                        let shots = data_root_cmd.join("screenshots");
                        let _ = std::fs::create_dir_all(&shots);
                        let ts = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let out = shots.join(format!("loomplay-{ts}.png"));
                        let _ = engine_cmd.screenshot_to_file(&out, false);
                    }
                    PlayerCommand::SetMiniOnTop(enable) => {
                        let mut guard = saved_mini_rect.lock().unwrap();
                        apply_mini_ontop(hwnd_raw, enable, &mut guard);
                    }
                    PlayerCommand::OpenVideoDialog => {
                        let eng = engine_cmd.clone();
                        std::thread::spawn(move || {
                            if let Some(path) = pick_video_file_dialog(hwnd_raw) {
                                let _ = eng.load_file(&path);
                            }
                        });
                    }
                    PlayerCommand::OpenFolderDialog => {
                        let eng = engine_cmd.clone();
                        std::thread::spawn(move || {
                            if let Some(dir) = pick_folder_dialog(hwnd_raw)
                                && let Ok(episodes) = scan_directory_episodes(&dir)
                                && let Some(first) = episodes.first()
                            {
                                let _ = eng.load_file(first);
                            }
                        });
                    }
                    PlayerCommand::DropPaths(paths) => {
                        for path in paths {
                            if path.is_dir() {
                                if let Ok(episodes) = scan_directory_episodes(&path)
                                    && let Some(first) = episodes.first()
                                {
                                    let _ = engine_cmd.load_file(first);
                                    break;
                                }
                            } else if is_supported_video(&path) {
                                let _ = engine_cmd.load_file(&path);
                                break;
                            } else if classify_external_file(&path) == ExternalFileKind::Subtitle {
                                let _ = engine_cmd.add_subtitle_file(&path);
                            }
                        }
                    }
                });

                // Event-driven GPUI refresh loop (sub-ms push wakeup, zero timer polling).
                let frame_rx = engine.frame_wakeup_rx();
                let win_handle = gpui::Window::window_handle(window);
                let _engine_keepalive = engine.clone();
                cx.spawn(async move |cx| {
                    let _keep = _engine_keepalive;
                    while frame_rx.recv().await.is_ok() {
                        let _ = cx.update_window(win_handle, |_, window, _| {
                            window.refresh();
                        });
                    }
                })
                .detach();

                let view = cx.new(|cx| {
                    PlayerShellView::new(
                        PlayerShellConfig {
                            hwnd_raw,
                            media_title,
                            adapter_name,
                            initial_view_state: ViewState {
                                fullscreen: args.fullscreen,
                                ..Default::default()
                            },
                            theme_mode: ThemeMode::Dark,
                            blur_enabled: args.blur_enabled,
                            acquire_frame,
                            on_presented: Some(on_presented),
                            on_video_resize: Some(on_video_resize),
                            on_command: Some(on_command),
                        },
                        cx,
                    )
                });

                window.focus(&view.read(cx).focus_handle().clone(), cx);

                // Lightweight metadata & cross-monitor refresh-rate sync (never polls video frames).
                if args.verify_mode.is_none() {
                    let view_sync = view.downgrade();
                    let engine_sync = engine.clone();
                    let manual_fps = args.display_fps_override.is_some();
                    let has_media_init = args.media_path.is_some();
                    cx.spawn(async move |cx| {
                        loop {
                            let monitor_hz = monitor_refresh_hz(hwnd_raw);
                            if !manual_fps && let Some(hz) = monitor_hz {
                                let _ = engine_sync.sync_display_fps(hz);
                            }
                            let snap = PlaybackSnapshot {
                                has_media: has_media_init || engine_sync.duration().is_some(),
                                position_secs: engine_sync.playback_time().unwrap_or(0.0),
                                duration_secs: engine_sync.duration().unwrap_or(0.0),
                                paused: engine_sync.is_paused(),
                                muted: engine_sync.is_muted(),
                                volume_pct: engine_sync.volume(),
                                speed: engine_sync.speed(),
                                hwdec: engine_sync.hwdec_current(),
                                monitor_hz,
                            };
                            let updated = cx.update(|cx| {
                                view_sync
                                    .update(cx, |v, cx| v.update_snapshot(snap, cx))
                                    .is_ok()
                            });
                            if !updated {
                                break;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(200))
                                .await;
                        }
                    })
                    .detach();
                }

                if let Some(mode) = args.verify_mode.clone()
                    && let Some(media_path) = args.media_path.clone()
                {
                    let out_path = args
                        .verify_out
                        .clone()
                        .unwrap_or_else(|| data_root.join(format!("phase1-{mode}.json")));
                    let cfg = VerifyConfig {
                        mode,
                        secs: args.verify_secs,
                        episode_switches: args.verify_switches,
                        media_path,
                        out_path,
                        log_path,
                    };
                    let view_weak = view.downgrade();
                    let engine_v = engine.clone();
                    let first_v = first_presented_us.clone();
                    cx.spawn(async move |cx| {
                        run_verification(cx, cfg, engine_v, view_weak, hwnd_raw, t_launch, first_v)
                            .await;
                    })
                    .detach();
                }

                view
            },
        );

        cx.spawn(async move |_| {
            if let Err(err) = open_task.await {
                eprintln!("[loomplay] open_window failed: {err:#}");
            }
        })
        .detach();
    });

    Ok(())
}
