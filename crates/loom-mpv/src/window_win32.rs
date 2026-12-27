//! Pure Win32 window helpers (zero `gpui` dependency):
//! - Query current monitor refresh rate (`display-fps-override` on cross-monitor moves).
//! - Single-window Mini Always-on-Top (`HWND_TOPMOST` + compact bounds save/restore).

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow,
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
