//! Pure Win32 window helpers (zero `gpui` dependency):
//! - Query current monitor refresh rate (`display-fps-override` on cross-monitor moves).
//! - Single-window Mini Always-on-Top (`HWND_TOPMOST` + compact bounds save/restore).

use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos,
};
use windows::core::PCWSTR;

const MINI_WIDTH_PX: i32 = 520;
const MINI_HEIGHT_PX: i32 = 293;
const MINI_MARGIN_PX: i32 = 28;

#[derive(Debug, Clone, Copy)]
pub struct SavedWindowRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// Queries the exact refresh rate (Hz) of the display monitor currently hosting `hwnd_raw`.
pub fn monitor_refresh_hz(hwnd_raw: isize) -> Option<f64> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_invalid() {
            return None;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut _).as_bool() {
            return None;
        }
        let mut devmode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut devmode,
        )
        .as_bool();
        if ok && devmode.dmDisplayFrequency > 1 {
            Some(f64::from(devmode.dmDisplayFrequency))
        } else {
            None
        }
    }
}

/// Applies or exits Single-Window Mini Always-on-Top mode (`HWND_TOPMOST` + compact bounds).
/// Preserves the single GPUI window and SwapChain without spawning a second PiP window.
pub fn apply_mini_ontop(hwnd_raw: isize, enable: bool, saved: &mut Option<SavedWindowRect>) {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if enable {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() && saved.is_none() {
                *saved = Some(SavedWindowRect {
                    left: rect.left,
                    top: rect.top,
                    width: (rect.right - rect.left).max(400),
                    height: (rect.bottom - rect.top).max(240),
                });
            }
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut _).as_bool() {
                let work = info.monitorInfo.rcWork;
                let x = (work.right - MINI_WIDTH_PX - MINI_MARGIN_PX).max(work.left);
                let y = (work.bottom - MINI_HEIGHT_PX - MINI_MARGIN_PX).max(work.top);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    MINI_WIDTH_PX,
                    MINI_HEIGHT_PX,
                    SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        } else if let Some(prev) = saved.take() {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                prev.left,
                prev.top,
                prev.width,
                prev.height,
                SWP_NOACTIVATE,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Opens a native Windows file/folder dialog on the calling thread.
fn run_open_dialog(
    owner_hwnd: isize,
    title: &str,
    pick_folders: bool,
    filters: &[(&str, &str)],
) -> Option<PathBuf> {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> Option<PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut opts = dialog.GetOptions().ok()?;
            opts |= FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST;
            if pick_folders {
                opts |= FOS_PICKFOLDERS;
            }
            dialog.SetOptions(opts).ok()?;

            let title_w = to_wide_nul(title);
            let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));

            let owned_filters: Vec<(Vec<u16>, Vec<u16>)> = filters
                .iter()
                .map(|(name, spec)| (to_wide_nul(name), to_wide_nul(spec)))
                .collect();
            if !owned_filters.is_empty() && !pick_folders {
                let specs: Vec<COMDLG_FILTERSPEC> = owned_filters
                    .iter()
                    .map(|(n, s)| COMDLG_FILTERSPEC {
                        pszName: PCWSTR(n.as_ptr()),
                        pszSpec: PCWSTR(s.as_ptr()),
                    })
                    .collect();
                let _ = dialog.SetFileTypes(&specs);
            }

            let owner = if owner_hwnd != 0 {
                Some(HWND(owner_hwnd as *mut std::ffi::c_void))
            } else {
                None
            };
            dialog.Show(owner).ok()?;
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = pwstr.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(pwstr.0 as *const std::ffi::c_void));
            path
        })();
        if com_ok {
            CoUninitialize();
        }
        result
    }
}

pub fn pick_video_file_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    run_open_dialog(
        owner_hwnd,
        "打开视频文件",
        false,
        &[
            (
                "视频文件",
                "*.mkv;*.mp4;*.mov;*.avi;*.webm;*.flv;*.ts;*.m2ts",
            ),
            ("所有文件", "*.*"),
        ],
    )
}

pub fn pick_folder_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    run_open_dialog(owner_hwnd, "打开视频文件夹", true, &[])
}

pub fn pick_subtitle_file_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    run_open_dialog(
        owner_hwnd,
        "加载外挂字幕",
        false,
        &[
            ("字幕文件", "*.ass;*.ssa;*.srt;*.sup;*.vtt"),
            ("所有文件", "*.*"),
        ],
    )
}

pub fn pick_danmaku_file_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    run_open_dialog(
        owner_hwnd,
        "加载本地弹幕",
        false,
        &[
            ("弹幕文件 (.xml / .ass)", "*.xml;*.ass"),
            ("所有文件", "*.*"),
        ],
    )
}
