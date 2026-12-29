//! Loomplay Windows x64 desktop entrypoint.
//!
//! Assembles the single GPUI window (`gpui_renderer_d3d11` consumer) with the headless
//! `loom-mpv` producer over same-LUID D3D11 3-slot Mailbox shared textures.

mod controller;
mod verify;

use anyhow::{Context, Result, bail};
use controller::{PlayerController, dispatch_controller_command};
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use gpui_platform_windows::WindowsPlatform;
use gpui_renderer_d3d11::video_layer::{self, AcquireFrameFn, OnPresentedFn};
use loom_mpv::dxgi::{adapter_for_hwnd, create_factory, select_adapter};
use loom_mpv::engine::{MpvEngine, MpvEngineConfig};
use loom_mpv::window_win32::monitor_refresh_hz;
use loom_player_core::presets::{GpuPreference, InterpolationPreset, UpscalerPreset};
use loom_player_core::settings::{ControlBarStyle, MaterialStyle, Settings, ThemePreference};
use loom_player_core::view_state::ViewState;
use loom_player_ui::shell::{
    OnCommandFn, OnRequestThumbnailFn, OnVideoResizeFn, PlayerShellConfig, PlayerShellView,
};
use loom_player_ui::tokens::ThemeMode;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use verify::{VerifyConfig, run_phase3_coexistence, run_verification};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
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
    gpu_preference: Option<GpuPreference>,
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
    verify_phase3: bool,
    material_override: Option<MaterialStyle>,
    bar_override: Option<ControlBarStyle>,
}

impl LaunchArgs {
    fn parse() -> Self {
        let mut args = Self {
            media_path: None,
            adapter_substr: None,
            gpu_preference: None,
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
            verify_phase3: false,
            material_override: None,
            bar_override: None,
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--adapter" => args.adapter_substr = it.next(),
                "--gpu" => {
                    if let Some(val) = it.next() {
                        args.gpu_preference = Some(match val.to_ascii_lowercase().as_str() {
                            "discrete" | "dgpu" => GpuPreference::Discrete,
                            "integrated" | "igpu" => GpuPreference::Integrated,
                            _ => GpuPreference::Auto,
                        });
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
                "--verify-phase3" => args.verify_phase3 = true,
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
                "--material" => {
                    if let Some(val) = it.next() {
                        args.material_override = Some(match val.to_ascii_lowercase().as_str() {
                            "glass" => MaterialStyle::Glass,
                            "mica" => MaterialStyle::Mica,
                            _ => MaterialStyle::Acrylic,
                        });
                    }
                }
                "--bar" => {
                    if let Some(val) = it.next() {
                        args.bar_override = Some(match val.to_ascii_lowercase().as_str() {
                            "capsule" => ControlBarStyle::Capsule,
                            _ => ControlBarStyle::Classic,
                        });
                    }
                }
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

fn apply_window_chrome(hwnd_raw: isize, material: MaterialStyle, fullscreen: bool) {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let corner: DWM_WINDOW_CORNER_PREFERENCE = if fullscreen {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
    }
    let backdrop = match material {
        MaterialStyle::Acrylic => DWM_SYSTEMBACKDROP_TYPE(3), // DWMSBT_TRANSIENTWINDOW
        MaterialStyle::Mica => DWMSBT_MAINWINDOW,
        MaterialStyle::Glass => DWM_SYSTEMBACKDROP_TYPE(1), // DWMSBT_NONE (legacy Blurred handles blur)
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const _,
            std::mem::size_of_val(&backdrop) as u32,
        );
    }
}

fn main() -> Result<()> {
    unsafe {
        SetUnhandledExceptionFilter(Some(crash_handler));
    }

    let t_launch = Instant::now();
    let args = LaunchArgs::parse();
    let is_verify_launch = args.verify_mode.is_some() || args.verify_phase3;
    let data_root = if is_verify_launch && args.data_root.is_none() {
        std::env::temp_dir().join("loomplay-verify")
    } else {
        resolve_data_root(args.data_root.clone())
    };
    let settings_outcome = Settings::load_safe(&data_root.join("settings.toml"));
    let settings = settings_outcome.settings;
    let settings_load_error = settings_outcome.load_error;
    let effective_gpu_pref = args.gpu_preference.unwrap_or(settings.gpu_preference);
    let dll_path = resolve_libmpv_dll(args.dll_path.clone())?;
    let factory = create_factory()?;
    let (adapter_info, _adapter) =
        select_adapter(&factory, effective_gpu_pref, args.adapter_substr.as_deref())?;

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
    let adapter_luid_hex = adapter_info.luid_hex();

    let effective_material = args.material_override.unwrap_or(settings.material_style);
    let effective_bar = args.bar_override.unwrap_or(settings.control_bar_style);
    let init_bg_appearance = match effective_material {
        MaterialStyle::Acrylic | MaterialStyle::Mica => WindowBackgroundAppearance::MicaBackdrop,
        MaterialStyle::Glass => WindowBackgroundAppearance::Blurred,
    };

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
                window_background: init_bg_appearance,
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
                apply_window_chrome(hwnd_raw, effective_material, args.fullscreen);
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
                            allow_user_mpv_conf: settings.allow_user_mpv_conf,
                            log_file: Some(log_path.clone()),
                        },
                        &consumer_dev,
                        initial_device_gen,
                    )
                    .expect("Starting MpvEngine"),
                );

                let shaders_dir = args
                    .shaders_dir
                    .clone()
                    .unwrap_or_else(|| data_root.join("shaders"));
                let initial_theme = match settings.theme {
                    ThemePreference::Dark => ThemeMode::Dark,
                    ThemePreference::Light => ThemeMode::Light,
                };
                let background_opacity = settings.background_opacity;
                let screenshot_enabled = settings.screenshot_enabled;
                let left_click_pause = settings.left_click_pause;
                let double_click_fullscreen = settings.double_click_fullscreen;
                let reduced_motion = settings.reduced_motion;

                let ctrl = Arc::new(Mutex::new(PlayerController::new(
                    data_root.clone(),
                    shaders_dir,
                    adapter_luid_hex.clone(),
                    settings,
                    settings_load_error,
                )));

                let _ = engine.apply_interpolation(args.interpolation);
                if let Some(hz) = args.display_fps_override {
                    let _ = engine.set_display_fps(hz);
                }
                if args.upscaler != UpscalerPreset::None {
                    ctrl.lock()
                        .unwrap()
                        .apply_upscaler_preset(&engine, args.upscaler.clone());
                }
                if args.verify_mode.is_some() || args.verify_phase3 {
                    let _ = engine.set_loop_file(true);
                }

                // Route media loading through PlayerController in BOTH interactive & verify modes
                // so `has_media == true`, empty state never covers the video, and controller logic is tested.
                if let Some(media) = &args.media_path {
                    ctrl.lock()
                        .unwrap()
                        .open_media_file(&engine, media.clone(), None);
                }

                let first_presented_us = Arc::new(AtomicU64::new(0));
                let observed_device_gen = Arc::new(AtomicU64::new(initial_device_gen));
                let engine_acquire = engine.clone();
                let gen_acquire = observed_device_gen.clone();
                let acquire_frame: AcquireFrameFn = Arc::new(move || {
                    let Some((latest_dev, _, latest_gen)) = video_layer::get_window_device(hwnd_raw)
                    else {
                        return (None, false);
                    };
                    // Strict device-generation isolation: if GPUI recreated its D3D11 device,
                    // fence off old SRVs immediately and return None until new generation renders.
                    if latest_gen != gen_acquire.load(Ordering::Acquire) {
                        gen_acquire.store(latest_gen, Ordering::Release);
                        engine_acquire.recover_device_lost(latest_dev, latest_gen);
                        return (None, false);
                    }
                    let res = engine_acquire.mailbox().acquire_for_display(latest_gen);
                    if res.needs_recovery
                        && engine_acquire.mailbox().take_abandoned_recovery_flag()
                    {
                        engine_acquire.recover_device_lost(latest_dev, latest_gen);
                        return (None, false);
                    }
                    (res.srv, res.switched)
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
                    if let Some((dev, _, dev_gen)) = video_layer::get_window_device(hwnd_raw) {
                        engine_resize.request_resize(dev, dev_gen, w, h);
                    }
                });

                let engine_cmd = engine.clone();
                let ctrl_cmd = ctrl.clone();
                let on_command: OnCommandFn = Arc::new(move |cmd| {
                    if let loom_player_ui::shell::PlayerCommand::SetMaterialStyle(mat) = &cmd {
                        apply_window_chrome(hwnd_raw, *mat, false);
                    }
                    dispatch_controller_command(&ctrl_cmd, &engine_cmd, hwnd_raw, cmd);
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

                let ctrl_thumb = ctrl.clone();
                let on_request_thumbnail: OnRequestThumbnailFn =
                    Arc::new(move |secs| ctrl_thumb.lock().unwrap().request_thumbnail(secs));

                let (continue_hint, initial_toast, thumb_ready_rx) = {
                    let c = ctrl.lock().unwrap();
                    (
                        c.continue_watching_hint(),
                        c.enhance.config_warning.clone(),
                        c.thumbnails.ready_rx(),
                    )
                };

                let view = cx.new(|cx| {
                    PlayerShellView::new(
                        PlayerShellConfig {
                            hwnd_raw,
                            media_title,
                            adapter_name,
                            adapter_luid: adapter_luid_hex,
                            initial_view_state: ViewState {
                                fullscreen: args.fullscreen,
                                ..Default::default()
                            },
                            theme_mode: initial_theme,
                            material_style: effective_material,
                            background_opacity,
                            control_bar_style: effective_bar,
                            blur_enabled: args.blur_enabled,
                            screenshot_enabled,
                            left_click_pause,
                            double_click_fullscreen,
                            reduced_motion,
                            initial_toast,
                            continue_watching: continue_hint,
                            acquire_frame,
                            on_presented: Some(on_presented),
                            on_video_resize: Some(on_video_resize),
                            on_command: Some(on_command),
                            on_request_thumbnail: Some(on_request_thumbnail),
                        },
                        window,
                        cx,
                    )
                });

                window.focus(&view.read(cx).focus_handle().clone(), cx);

                // Push newly extracted hover thumbnails directly to the UI (works while cursor is stationary).
                let view_thumb = view.downgrade();
                cx.spawn(async move |cx| {
                    while let Ok((key, bytes)) = thumb_ready_rx.recv().await {
                        let ok = cx.update(|cx| {
                            view_thumb
                                .update(cx, |v, cx| {
                                    v.on_thumbnail_ready(&key.path, key.bucket_secs, bytes, cx);
                                })
                                .is_ok()
                        });
                        if !ok {
                            break;
                        }
                    }
                })
                .detach();

                // Unified adaptive UI sync loop (runs in BOTH interactive & verification modes):
                // - 33ms danmaku cadence ONLY when danmaku is loaded, enabled, and playing.
                // - ~200-250ms metadata check otherwise; `sync_ui_state` only notifies on actual diff.
                // - Monitor refresh rate & cross-adapter check at 1Hz (not 5Hz).
                let view_sync = view.downgrade();
                let engine_sync = engine.clone();
                let ctrl_sync = ctrl.clone();
                let manual_fps = args.display_fps_override.is_some();
                let render_luid = adapter_luid;
                let is_verify = args.verify_mode.is_some() || args.verify_phase3;
                cx.spawn(async move |cx| {
                    let mut last_meta_sync = Instant::now() - Duration::from_secs(1);
                    let mut last_monitor_check = Instant::now() - Duration::from_secs(2);
                    let mut cached_monitor_hz = monitor_refresh_hz(hwnd_raw);
                    let dxgi_factory = create_factory().ok();

                    loop {
                        let fast_dm = {
                            let mut c = ctrl_sync.lock().unwrap();
                            if !is_verify {
                                c.tick_danmaku(&engine_sync);
                            }
                            c.needs_fast_danmaku_tick(&engine_sync)
                        };

                        let now = Instant::now();
                        let meta_interval = if engine_sync.is_paused() {
                            Duration::from_millis(250)
                        } else {
                            Duration::from_millis(200)
                        };

                        if now.saturating_duration_since(last_meta_sync) >= meta_interval {
                            last_meta_sync = now;

                            if now.saturating_duration_since(last_monitor_check)
                                >= Duration::from_secs(1)
                            {
                                last_monitor_check = now;
                                cached_monitor_hz = monitor_refresh_hz(hwnd_raw);
                                if !manual_fps && let Some(hz) = cached_monitor_hz {
                                    let _ = engine_sync.sync_display_fps(hz);
                                }
                                if let Some(ref f) = dxgi_factory
                                    && let Some(mon_adapter) = adapter_for_hwnd(f, hwnd_raw)
                                {
                                    let cross = mon_adapter.luid_low != render_luid.0
                                        || mon_adapter.luid_high != render_luid.1;
                                    let mut c = ctrl_sync.lock().unwrap();
                                    c.enhance.cross_adapter_warning = if cross {
                                        Some(format!(
                                            "当前窗口位于跨适配器显示器（{}），可能增加合成拷贝开销",
                                            mon_adapter.name
                                        ))
                                    } else {
                                        None
                                    };
                                }
                            }

                            let ui_sync = {
                                let mut c = ctrl_sync.lock().unwrap();
                                if !is_verify {
                                    c.tick_skip_and_completion(&engine_sync);
                                }
                                c.build_ui_snapshots(&engine_sync, cached_monitor_hz)
                            };
                            let updated = cx.update(|cx| {
                                view_sync
                                    .update(cx, |v, cx| {
                                        v.sync_ui_state(
                                            ui_sync.snapshot,
                                            ui_sync.tracks,
                                            ui_sync.danmaku,
                                            ui_sync.enhance,
                                            ui_sync.episodes,
                                            ui_sync.current_episode,
                                            ui_sync.auto_next,
                                            ui_sync.media_title,
                                            cx,
                                        )
                                    })
                                    .is_ok()
                            });
                            if !updated {
                                ctrl_sync
                                    .lock()
                                    .unwrap()
                                    .persist_current_episode(&engine_sync, None);
                                break;
                            }
                        }

                        let sleep_ms = if fast_dm && !is_verify { 33 } else { 200 };
                        cx.background_executor()
                            .timer(Duration::from_millis(sleep_ms))
                            .await;
                    }
                })
                .detach();

                if args.verify_phase3 {
                    let out_path = args
                        .verify_out
                        .clone()
                        .unwrap_or_else(|| data_root.join("phase3-coexistence.json"));
                    let view_weak = view.downgrade();
                    let engine_v = engine.clone();
                    let ctrl_v = ctrl.clone();
                    let root_v = data_root.clone();
                    cx.spawn(async move |cx| {
                        run_phase3_coexistence(
                            cx, engine_v, ctrl_v, view_weak, hwnd_raw, root_v, out_path, log_path,
                        )
                        .await;
                    })
                    .detach();
                } else if let Some(mode) = args.verify_mode.clone()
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
                    let ctrl_v = ctrl.clone();
                    let first_v = first_presented_us.clone();
                    cx.spawn(async move |cx| {
                        run_verification(
                            cx, cfg, engine_v, ctrl_v, view_weak, hwnd_raw, t_launch, first_v,
                        )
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
