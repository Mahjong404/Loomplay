//! DXGI adapter discovery, same-LUID D3D11 device creation, and strict raw-HRESULT
//! `IDXGIKeyedMutex::AcquireSync` checking.

use anyhow::{Context, Result, bail};
use loom_player_core::presets::GpuPreference;
use serde::Serialize;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1,
    IDXGIFactory6, IDXGIKeyedMutex,
};
use windows::Win32::Graphics::Gdi::{
    HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint,
    MonitorFromWindow,
};
use windows::core::{HRESULT, Interface};

/// Strict HRESULT classification for `IDXGIKeyedMutex::AcquireSync`.
///
/// `windows::core::Result` treats positive HRESULTs (`WAIT_TIMEOUT = 0x102`,
/// `WAIT_ABANDONED = 0x80`) as `Ok(())`, which would silently permit lockless races.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyedMutexAcquire {
    Acquired,
    Timeout,
    Abandoned,
    Error(i32),
}

pub fn acquire_keyed_mutex_strict(
    km: &IDXGIKeyedMutex,
    key: u64,
    timeout_ms: u32,
) -> KeyedMutexAcquire {
    // SAFETY: `km` is a valid COM interface pointer; invoking AcquireSync through its raw
    // vtable preserves the exact HRESULT instead of collapsing positive wait codes into Ok(()).
    let hr: HRESULT =
        unsafe { (Interface::vtable(km).AcquireSync)(Interface::as_raw(km), key, timeout_ms) };
    match hr.0 {
        0 => KeyedMutexAcquire::Acquired,
        0x0000_0102 => KeyedMutexAcquire::Timeout,
        0x0000_0080 => KeyedMutexAcquire::Abandoned,
        other => KeyedMutexAcquire::Error(other),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AdapterInfo {
    pub index: u32,
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub luid_low: u32,
    pub luid_high: i32,
    pub dedicated_vram_mb: u64,
    pub is_software: bool,
}

impl AdapterInfo {
    pub fn luid_hex(&self) -> String {
        format!("{:08x}:{:08x}", self.luid_high as u32, self.luid_low)
    }
}

pub fn create_factory() -> Result<IDXGIFactory6> {
    unsafe {
        CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS::default()).context("CreateDXGIFactory2")
    }
}

pub fn list_adapters(factory: &IDXGIFactory6) -> Result<Vec<(AdapterInfo, IDXGIAdapter1)>> {
    let mut out = Vec::new();
    for index in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let desc = unsafe { adapter.GetDesc1() }?;
        let name = String::from_utf16_lossy(&desc.Description)
            .trim_matches('\0')
            .to_string();
        let is_software = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
        out.push((
            AdapterInfo {
                index,
                name,
                vendor_id: desc.VendorId,
                device_id: desc.DeviceId,
                luid_low: desc.AdapterLuid.LowPart,
                luid_high: desc.AdapterLuid.HighPart,
                dedicated_vram_mb: (desc.DedicatedVideoMemory as u64) / (1024 * 1024),
                is_software,
            },
            adapter,
        ));
    }
    Ok(out)
}

pub fn find_adapter_by_substr(
    factory: &IDXGIFactory6,
    substr: &str,
) -> Result<(AdapterInfo, IDXGIAdapter1)> {
    let needle = substr.to_lowercase();
    for (info, adapter) in list_adapters(factory)? {
        if !info.is_software && info.name.to_lowercase().contains(&needle) {
            return Ok((info, adapter));
        }
    }
    bail!("No hardware DXGI adapter matching substring '{substr}'")
}

pub fn find_adapter_by_luid(
    factory: &IDXGIFactory6,
    luid_low: u32,
    luid_high: i32,
) -> Result<(AdapterInfo, IDXGIAdapter1)> {
    for (info, adapter) in list_adapters(factory)? {
        if info.luid_low == luid_low && info.luid_high == luid_high {
            return Ok((info, adapter));
        }
    }
    bail!("No DXGI adapter matching LUID {luid_high:08x}:{luid_low:08x}")
}

/// Finds the hardware DXGI adapter whose enumerated outputs own `monitor`.
pub fn find_adapter_for_monitor(
    factory: &IDXGIFactory6,
    monitor: HMONITOR,
) -> Result<Option<(AdapterInfo, IDXGIAdapter1)>> {
    if monitor.is_invalid() {
        return Ok(None);
    }
    for (info, adapter) in list_adapters(factory)? {
        if info.is_software {
            continue;
        }
        for out_idx in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(out_idx) }) else {
                break;
            };
            if let Ok(desc) = unsafe { output.GetDesc() }
                && desc.Monitor == monitor
            {
                return Ok(Some((info, adapter)));
            }
        }
    }
    Ok(None)
}

/// Returns the hardware adapter driving the monitor that currently hosts `hwnd_raw`.
pub fn adapter_for_hwnd(factory: &IDXGIFactory6, hwnd_raw: isize) -> Option<AdapterInfo> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    find_adapter_for_monitor(factory, monitor)
        .ok()
        .flatten()
        .map(|(info, _)| info)
}

/// Selects a hardware adapter honoring an optional explicit substring override,
/// then [`GpuPreference`]:
/// - `Auto`: prefers the hardware adapter owning the primary startup monitor, falling back to
///   the first enumerated hardware adapter.
/// - `Discrete`: highest dedicated VRAM.
/// - `Integrated`: lowest dedicated VRAM.
pub fn select_adapter(
    factory: &IDXGIFactory6,
    preference: GpuPreference,
    substr_override: Option<&str>,
) -> Result<(AdapterInfo, IDXGIAdapter1)> {
    if let Some(substr) = substr_override
        && !substr.is_empty()
    {
        return find_adapter_by_substr(factory, substr);
    }
    if preference == GpuPreference::Auto {
        let primary_monitor =
            unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        if let Ok(Some(matched)) = find_adapter_for_monitor(factory, primary_monitor) {
            return Ok(matched);
        }
    }
    let hw: Vec<(AdapterInfo, IDXGIAdapter1)> = list_adapters(factory)?
        .into_iter()
        .filter(|(info, _)| !info.is_software)
        .collect();
    if hw.is_empty() {
        bail!("No hardware DXGI adapter found");
    }
    let chosen = match preference {
        GpuPreference::Auto => hw.into_iter().next(),
        GpuPreference::Discrete => hw
            .into_iter()
            .max_by_key(|(info, _)| info.dedicated_vram_mb),
        GpuPreference::Integrated => hw
            .into_iter()
            .min_by_key(|(info, _)| info.dedicated_vram_mb),
    };
    chosen.context("Failed to select hardware DXGI adapter")
}

pub fn create_d3d11_on_adapter(
    adapter: &IDXGIAdapter1,
) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .context("D3D11CreateDevice on specified IDXGIAdapter1")?;
    }
    Ok((
        device.context("D3D11CreateDevice returned null device")?,
        context.context("D3D11CreateDevice returned null context")?,
    ))
}
