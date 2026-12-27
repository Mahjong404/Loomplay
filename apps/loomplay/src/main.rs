//! Loomplay Windows x64 desktop entrypoint.
//!
//! Assembles the single GPUI window (`gpui_renderer_d3d11` consumer) with the headless
//! `loom-mpv` producer over same-LUID D3D11 3-slot Mailbox shared textures.

use anyhow::{Context, Result, bail};
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use gpui_platform_windows::WindowsPlatform;
use gpui_renderer_d3d11::video_layer::{self, AcquireFrameFn, OnPresentedFn};
use loom_mpv::dxgi::{create_factory, select_adapter};
use loom_mpv::engine::{MpvEngine, MpvEngineConfig};
use loom_player_core::presets::GpuPreference;
use loom_player_core::view_state::ViewState;
use loom_player_ui::shell::{PlayerShellConfig, PlayerShellView};
use loom_player_ui::tokens::ThemeMode;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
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
    hwdec: String,
    dll_path: Option<PathBuf>,
    data_root: Option<PathBuf>,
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
            hwdec: "auto-safe".to_string(),
            dll_path: None,
            data_root: None,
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
                "--hwdec" => {
                    if let Some(val) = it.next() {
                        args.hwdec = val;
                    }
                }
                "--dll" => args.dll_path = it.next().map(PathBuf::from),
                "--root" => args.data_root = it.next().map(PathBuf::from),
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

                let engine = Arc::new(
                    MpvEngine::start(
                        MpvEngineConfig {
                            dll_path,
                            data_root: data_root.clone(),
                            initial_video_size: [init_w, init_h],
                            adapter_luid,
                            hwdec: args.hwdec.clone(),
                            audio_enabled: args.audio_enabled,
                            log_file: Some(data_root.join("logs").join("loomplay-mpv.log")),
                        },
                        &consumer_dev,
                    )
                    .expect("Starting MpvEngine"),
                );

                if let Some(media) = &args.media_path
                    && let Err(err) = engine.load_file(media)
                {
                    eprintln!("[loomplay] failed to load {}: {err:#}", media.display());
                }

                let observed_device_gen = Arc::new(AtomicU64::new(initial_device_gen));
                let engine_acquire = engine.clone();
                let gen_acquire = observed_device_gen.clone();
                let acquire_frame: AcquireFrameFn = Arc::new(move || {
                    if let Some((latest_dev, _, latest_gen)) =
                        video_layer::get_window_device(hwnd_raw)
                        && latest_gen != gen_acquire.load(Ordering::Acquire)
                    {
                        let size = engine_acquire.mailbox_stats().size;
                        if engine_acquire
                            .resize_mailbox(&latest_dev, size[0], size[1], true)
                            .is_ok()
                        {
                            gen_acquire.store(latest_gen, Ordering::Release);
                        }
                    }
                    engine_acquire.mailbox().acquire_for_display()
                });

                let engine_pres = engine.clone();
                let on_presented: OnPresentedFn = Arc::new(move |switched: bool| {
                    if switched {
                        engine_pres.notify_presented();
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

                cx.new(|_| {
                    PlayerShellView::new(PlayerShellConfig {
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
                    })
                })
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
