//! Minimal isolated video underlay + Dual-Kawase real-time backdrop blur layer
//! for Loomplay (zero changes to the `gpui` core crate).
//!
//! Includes:
//! - Strict raw-HRESULT `IDXGIKeyedMutex::AcquireSync` checking (`S_OK` vs `WAIT_TIMEOUT` / `WAIT_ABANDONED`)
//! - 3-slot mailbox consumer hook (safe paused redraws, zero writer blocking)
//! - D3D11 GPU Timestamp queries measuring true GPU execution time of blur + glass composite
//! - Post-`Present()` notification hook for accurate `mpv_render_context_report_swap()`
//! - Device-lost generation counter & resource rebuild support

use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use anyhow::{Context, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_ASYNC_GETDATA_DONOTFLUSH, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_WRITE,
    D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT, D3D11_QUERY_DESC,
    D3D11_QUERY_TIMESTAMP, D3D11_QUERY_TIMESTAMP_DISJOINT, D3D11_RASTERIZER_DESC,
    D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11Query, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;
use windows::core::{HRESULT, Interface, PCSTR};

/// Strict HRESULT result for `IDXGIKeyedMutex::AcquireSync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyedMutexAcquire {
    Acquired,
    Timeout,
    Abandoned,
    Error(i32),
}

pub fn acquire_keyed_mutex_strict(km: &IDXGIKeyedMutex, key: u64, timeout_ms: u32) -> KeyedMutexAcquire {
    let hr: HRESULT = unsafe { (Interface::vtable(km).AcquireSync)(Interface::as_raw(km), key, timeout_ms) };
    match hr.0 {
        0 => KeyedMutexAcquire::Acquired,
        0x0000_0102 => KeyedMutexAcquire::Timeout,
        0x0000_0080 => KeyedMutexAcquire::Abandoned,
        other => KeyedMutexAcquire::Error(other),
    }
}

/// Screen-space rectangle describing a blurred glass panel placed above the video layer.
#[derive(Clone, Copy, Debug)]
pub struct GlassBlurRect {
    /// `[x, y, width, height]` in device pixels.
    pub rect: [f32; 4],
    /// Corner radius in device pixels.
    pub radius: f32,
    /// Tint color `[r, g, b, a]` (straight alpha, blended over blurred video).
    pub tint: [f32; 4],
    /// Border highlight color `[r, g, b, a]`.
    pub border: [f32; 4],
    /// `[saturation, grain_strength, luminosity_mix, mode]` where:
    /// - `mode == 0.0`: Glass (Dual-Kawase + tint baseline)
    /// - `mode == 1.0`: Acrylic (saturation boost + micro-noise + luminosity blend)
    /// - `mode == 2.0`: Mica (soft desaturate + calm tint)
    pub material_params: [f32; 4],
}

/// Consumer-side frame acquisition hook supplied by the host (e.g. 3-slot mailbox).
/// Returns `(Option<SRV>, switched_to_new_frame)`.
pub type AcquireFrameFn = Arc<dyn Fn() -> (Option<ID3D11ShaderResourceView>, bool) + Send + Sync>;

/// Post-`Present()` callback (fires right after `swap_chain.Present()` returns).
pub type OnPresentedFn = Arc<dyn Fn(bool) + Send + Sync>;

/// Per-frame video & glass state attached to a GPUI window HWND.
#[derive(Clone)]
pub struct VideoFrameState {
    /// Returns the currently displayed SRV (acquiring newer published slot if available,
    /// or re-returning the held displayed slot on pause/hover redraws).
    pub acquire_frame: AcquireFrameFn,
    /// Fired immediately after `swap_chain.Present()` finishes; argument is whether this
    /// draw consumed a newly published video frame.
    pub on_presented: Option<OnPresentedFn>,
    /// Target video rectangle `[x, y, width, height]` in device pixels.
    pub video_rect: [f32; 4],
    /// Corner radius for the video rectangle in device pixels.
    pub video_radius: f32,
    /// Optional real-time blurred glass panels drawn directly below GPUI UI primitives.
    pub blur_rects: Vec<GlassBlurRect>,
}

#[derive(Clone)]
struct RegisteredWindow {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    device_generation: u64,
    frame: Option<VideoFrameState>,
    last_draw_switched_frame: bool,
}

static PREFERRED_LUID: OnceLock<Mutex<Option<(u32, i32)>>> = OnceLock::new();
static TOPMOST_COMPOSITION: AtomicBool = AtomicBool::new(false);
static DEVICE_GEN_COUNTER: AtomicU64 = AtomicU64::new(1);
static WINDOWS: OnceLock<Mutex<HashMap<isize, RegisteredWindow>>> = OnceLock::new();
static BLUR_CPU_US: OnceLock<Mutex<Vec<f64>>> = OnceLock::new();
static BLUR_GPU_US: OnceLock<Mutex<Vec<f64>>> = OnceLock::new();
static PRESENT_INTERVAL_MS: OnceLock<Mutex<Vec<f64>>> = OnceLock::new();
static LAST_PRESENT_INSTANT: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();
static CAPTURE_PATH: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();

fn win_map() -> &'static Mutex<HashMap<isize, RegisteredWindow>> {
    WINDOWS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_preferred_adapter_luid(luid_low: u32, luid_high: i32) {
    *PREFERRED_LUID.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some((luid_low, luid_high));
}

pub fn preferred_adapter_luid() -> Option<(u32, i32)> {
    PREFERRED_LUID.get_or_init(|| Mutex::new(None)).lock().unwrap().to_owned()
}

pub fn set_topmost_composition(topmost: bool) {
    TOPMOST_COMPOSITION.store(topmost, Ordering::Release);
}

pub fn topmost_composition() -> bool {
    TOPMOST_COMPOSITION.load(Ordering::Acquire)
}

pub fn request_capture_png(path: std::path::PathBuf) {
    *CAPTURE_PATH.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(path);
}

pub fn take_capture_path() -> Option<std::path::PathBuf> {
    CAPTURE_PATH.get_or_init(|| Mutex::new(None)).lock().unwrap().take()
}

pub fn save_texture_bmp(
    device: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    tex: &ID3D11Texture2D,
    width: u32,
    height: u32,
    out_path: &std::path::Path,
) -> Result<()> {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_USAGE_STAGING,
    };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    unsafe {
        let mut staging: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        ctx.CopyResource(&staging, tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let src = mapped.pData as *const u8;
        let pitch = mapped.RowPitch as usize;
        if let Some(p) = out_path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let w = width as i32;
        let h = -(height as i32);
        let img_size = width * height * 4;
        let mut bmp = Vec::with_capacity(54 + img_size as usize);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(54 + img_size).to_le_bytes());
        bmp.extend_from_slice(&[0u8; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&w.to_le_bytes());
        bmp.extend_from_slice(&h.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&img_size.to_le_bytes());
        bmp.extend_from_slice(&[0u8; 16]);
        for y in 0..height as usize {
            let row = std::slice::from_raw_parts(src.add(y * pitch), (width * 4) as usize);
            bmp.extend_from_slice(row);
        }
        ctx.Unmap(&staging, 0);
        std::fs::write(out_path, bmp)?;
    }
    Ok(())
}

pub(crate) fn register_window_device(hwnd: HWND, device: &ID3D11Device, context: &ID3D11DeviceContext) {
    let generation = DEVICE_GEN_COUNTER.fetch_add(1, Ordering::AcqRel);
    let mut map = win_map().lock().unwrap();
    let frame = map.get(&(hwnd.0 as isize)).and_then(|w| w.frame.clone());
    map.insert(
        hwnd.0 as isize,
        RegisteredWindow {
            device: device.clone(),
            context: context.clone(),
            device_generation: generation,
            frame,
            last_draw_switched_frame: false,
        },
    );
}

pub fn get_window_device(hwnd_raw: isize) -> Option<(ID3D11Device, ID3D11DeviceContext, u64)> {
    let map = win_map().lock().unwrap();
    map.get(&hwnd_raw)
        .map(|w| (w.device.clone(), w.context.clone(), w.device_generation))
}

pub fn any_window_device() -> Option<(isize, ID3D11Device, ID3D11DeviceContext, u64)> {
    let map = win_map().lock().unwrap();
    map.iter()
        .next()
        .map(|(&h, w)| (h, w.device.clone(), w.context.clone(), w.device_generation))
}

pub fn set_video_frame(hwnd_raw: isize, frame: Option<VideoFrameState>) {
    let mut map = win_map().lock().unwrap();
    if let Some(entry) = map.get_mut(&hwnd_raw) {
        entry.frame = frame;
    }
}

pub fn remove_window_device(hwnd_raw: isize) {
    let mut map = win_map().lock().unwrap();
    map.remove(&hwnd_raw);
}

pub(crate) fn get_video_frame(hwnd: HWND) -> Option<VideoFrameState> {
    let map = win_map().lock().unwrap();
    map.get(&(hwnd.0 as isize)).and_then(|w| w.frame.clone())
}

pub(crate) fn mark_draw_switched(hwnd: HWND, switched: bool) {
    let mut map = win_map().lock().unwrap();
    if let Some(entry) = map.get_mut(&(hwnd.0 as isize)) {
        entry.last_draw_switched_frame = switched;
    }
}

pub(crate) fn notify_presented(hwnd: HWND) {
    let now = std::time::Instant::now();
    {
        let mut last = LAST_PRESENT_INSTANT.get_or_init(|| Mutex::new(None)).lock().unwrap();
        if let Some(prev) = *last {
            let ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            let mut v = PRESENT_INTERVAL_MS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
            if v.len() > 4000 {
                v.drain(0..2000);
            }
            v.push(ms);
        }
        *last = Some(now);
    }

    let (cb, switched) = {
        let mut map = win_map().lock().unwrap();
        if let Some(entry) = map.get_mut(&(hwnd.0 as isize)) {
            let sw = entry.last_draw_switched_frame;
            entry.last_draw_switched_frame = false;
            (entry.frame.as_ref().and_then(|f| f.on_presented.clone()), sw)
        } else {
            (None, false)
        }
    };
    if let Some(cb) = cb {
        cb(switched);
    }
}

fn push_bounded(lock: &OnceLock<Mutex<Vec<f64>>>, val: f64) {
    let mut v = lock.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    if v.len() > 4000 {
        v.drain(0..2000);
    }
    v.push(val);
}

pub fn take_blur_cpu_costs_us() -> Vec<f64> {
    let mut v = BLUR_CPU_US.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    std::mem::take(&mut *v)
}

pub fn take_blur_gpu_costs_us() -> Vec<f64> {
    let mut v = BLUR_GPU_US.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    std::mem::take(&mut *v)
}

pub fn take_present_intervals_ms() -> Vec<f64> {
    *LAST_PRESENT_INSTANT.get_or_init(|| Mutex::new(None)).lock().unwrap() = None;
    let mut v = PRESENT_INTERVAL_MS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    std::mem::take(&mut *v)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BlitParams {
    viewport: [f32; 2],
    tex_size: [f32; 2],
    rect: [f32; 4],
    video_rect: [f32; 4],
    radius: f32,
    blur_offset: f32,
    _pad: [f32; 2],
    tint: [f32; 4],
    border: [f32; 4],
    material_params: [f32; 4],
}

const VIDEO_HLSL: &str = r#"
cbuffer Params : register(b0) {
    float2 viewport;
    float2 tex_size;
    float4 rect;
    float4 video_rect;
    float radius;
    float blur_offset;
    float2 _pad;
    float4 tint;
    float4 border;
    float4 material_params;
};

Texture2D src_tex : register(t0);
SamplerState lin_samp : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
    float2 px  : TEXCOORD1;
};

VSOut vs_fullscreen(uint id : SV_VertexID) {
    VSOut o;
    float2 p = float2((id == 1 || id == 3) ? 1.0 : 0.0, (id >= 2) ? 1.0 : 0.0);
    o.uv = p;
    o.px = p * viewport;
    o.pos = float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    return o;
}

VSOut vs_rect(uint id : SV_VertexID) {
    VSOut o;
    float2 p = float2((id == 1 || id == 3) ? 1.0 : 0.0, (id >= 2) ? 1.0 : 0.0);
    float2 px = rect.xy + p * rect.zw;
    o.px = px;
    o.uv = p;
    o.pos = float4((px.x / viewport.x) * 2.0 - 1.0, 1.0 - (px.y / viewport.y) * 2.0, 0.0, 1.0);
    return o;
}

float sd_round_box(float2 p, float2 half_size, float r) {
    float rr = min(r, min(half_size.x, half_size.y));
    float2 q = abs(p) - half_size + rr;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rr;
}

float4 ps_video(VSOut i) : SV_Target {
    float2 half_s = rect.zw * 0.5;
    float d = sd_round_box(i.px - (rect.xy + half_s), half_s, radius);
    float alpha = saturate(0.5 - d);
    if (alpha <= 0.001) discard;
    float3 col = src_tex.Sample(lin_samp, i.uv).rgb;
    return float4(col * alpha, alpha);
}

// Dual-Kawase downsample (5 taps)
float4 ps_kawase_down(VSOut i) : SV_Target {
    float2 hp = (0.5 / max(tex_size, float2(1.0, 1.0))) * blur_offset;
    float4 sum = src_tex.Sample(lin_samp, i.uv) * 4.0;
    sum += src_tex.Sample(lin_samp, i.uv + float2(-hp.x, -hp.y));
    sum += src_tex.Sample(lin_samp, i.uv + float2( hp.x, -hp.y));
    sum += src_tex.Sample(lin_samp, i.uv + float2(-hp.x,  hp.y));
    sum += src_tex.Sample(lin_samp, i.uv + float2( hp.x,  hp.y));
    return float4(sum.rgb * 0.125, 1.0);
}

// Dual-Kawase upsample (8 taps)
float4 ps_kawase_up(VSOut i) : SV_Target {
    float2 hp = (0.5 / max(tex_size, float2(1.0, 1.0))) * blur_offset;
    float4 sum = 0.0;
    sum += src_tex.Sample(lin_samp, i.uv + float2(-hp.x * 2.0, 0.0));
    sum += src_tex.Sample(lin_samp, i.uv + float2(-hp.x, hp.y)) * 2.0;
    sum += src_tex.Sample(lin_samp, i.uv + float2(0.0, hp.y * 2.0));
    sum += src_tex.Sample(lin_samp, i.uv + float2(hp.x, hp.y)) * 2.0;
    sum += src_tex.Sample(lin_samp, i.uv + float2(hp.x * 2.0, 0.0));
    sum += src_tex.Sample(lin_samp, i.uv + float2(hp.x, -hp.y)) * 2.0;
    sum += src_tex.Sample(lin_samp, i.uv + float2(0.0, -hp.y * 2.0));
    sum += src_tex.Sample(lin_samp, i.uv + float2(-hp.x, -hp.y)) * 2.0;
    return float4(sum.rgb / 12.0, 1.0);
}

// Real-time frosted glass / Fluent Acrylic / Mica sampled from blurred video texture
float hash12(float2 p) {
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float4 ps_glass(VSOut i) : SV_Target {
    float2 half_s = rect.zw * 0.5;
    float d = sd_round_box(i.px - (rect.xy + half_s), half_s, radius);
    float outer = saturate(0.5 - d);
    if (outer <= 0.001) discard;

    float2 vuv = saturate((i.px - video_rect.xy) / max(video_rect.zw, float2(1.0, 1.0)));
    float3 blurred = src_tex.Sample(lin_samp, vuv).rgb;

    float sat = material_params.x;
    float grain = material_params.y;
    float lum_mix = material_params.z;
    float mode = material_params.w;

    float3 base = blurred;
    if (mode > 0.5) {
        float luma = dot(blurred, float3(0.2126, 0.7152, 0.0722));
        float3 saturated = lerp(float3(luma, luma, luma), blurred, sat);
        // Subtle luminosity leveling inspired by Windows Fluent Acrylic / Mica.
        float3 lum_layer = lerp(saturated, float3(luma, luma, luma) * 0.55 + tint.rgb * 0.45, lum_mix);
        base = saturate(lum_layer);
    }

    float3 tinted = lerp(base, tint.rgb, tint.a);

    if (grain > 0.0001) {
        float n = (hash12(floor(i.px)) - 0.5) * grain;
        tinted = saturate(tinted + n);
    }

    float edge = saturate(1.0 - abs(d + 0.5));
    // Subtle top-edge specular sheen on Acrylic panels.
    float top_boost = (mode > 0.5 && mode < 1.5) ? saturate(1.0 - (i.px.y - rect.y) / 14.0) * 0.08 : 0.0;
    float3 final_rgb = lerp(tinted + top_boost, border.rgb, edge * border.a);
    return float4(final_rgb * outer, outer);
}
"#;

struct BlurTargets {
    w: u32,
    h: u32,
    half_rtv: ID3D11RenderTargetView,
    half_srv: ID3D11ShaderResourceView,
    qtr_rtv: ID3D11RenderTargetView,
    qtr_srv: ID3D11ShaderResourceView,
    eig_rtv: ID3D11RenderTargetView,
    eig_srv: ID3D11ShaderResourceView,
    out_rtv: ID3D11RenderTargetView,
    out_srv: ID3D11ShaderResourceView,
}

struct GpuTimerSlot {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
    in_flight: bool,
}

pub(crate) struct VideoLayerPass {
    vs_full: ID3D11VertexShader,
    vs_rect: ID3D11VertexShader,
    ps_video: ID3D11PixelShader,
    ps_down: ID3D11PixelShader,
    ps_up: ID3D11PixelShader,
    ps_glass: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend_alpha: ID3D11BlendState,
    blend_opaque: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    blur: Option<BlurTargets>,
    gpu_timers: Vec<GpuTimerSlot>,
    timer_cursor: usize,
}

fn compile_shader(entry: &str, target: &str) -> Result<Vec<u8>> {
    unsafe {
        let mut blob = None;
        let mut errs = None;
        let hr = D3DCompile(
            VIDEO_HLSL.as_ptr() as *const _,
            VIDEO_HLSL.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(format!("{entry}\0").as_ptr()),
            PCSTR(format!("{target}\0").as_ptr()),
            0,
            0,
            &mut blob,
            Some(&mut errs),
        );
        if hr.is_err() {
            let msg = errs
                .map(|b| {
                    let s = std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize());
                    String::from_utf8_lossy(s).into_owned()
                })
                .unwrap_or_else(|| format!("{hr:?}"));
            anyhow::bail!("D3DCompile({entry}) failed: {msg}");
        }
        let b = blob.unwrap();
        let bytes = std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize());
        Ok(bytes.to_vec())
    }
}

fn make_rt(device: &ID3D11Device, w: u32, h: u32) -> Result<(ID3D11RenderTargetView, ID3D11ShaderResourceView)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w.max(1),
        Height: h.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    let mut rtv: Option<ID3D11RenderTargetView> = None;
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
        device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
    }
    Ok((rtv.unwrap(), srv.unwrap()))
}

fn make_gpu_timers(device: &ID3D11Device, count: usize) -> Vec<GpuTimerSlot> {
    let mut slots = Vec::with_capacity(count);
    let q_disjoint = D3D11_QUERY_DESC {
        Query: D3D11_QUERY_TIMESTAMP_DISJOINT,
        MiscFlags: 0,
    };
    let q_ts = D3D11_QUERY_DESC {
        Query: D3D11_QUERY_TIMESTAMP,
        MiscFlags: 0,
    };
    for _ in 0..count {
        unsafe {
            let mut d = None;
            let mut s = None;
            let mut e = None;
            if device.CreateQuery(&q_disjoint, Some(&mut d)).is_ok()
                && device.CreateQuery(&q_ts, Some(&mut s)).is_ok()
                && device.CreateQuery(&q_ts, Some(&mut e)).is_ok()
            {
                slots.push(GpuTimerSlot {
                    disjoint: d.unwrap(),
                    start: s.unwrap(),
                    end: e.unwrap(),
                    in_flight: false,
                });
            }
        }
    }
    slots
}

impl VideoLayerPass {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let mut vs_full = None;
            let mut vs_rect = None;
            let mut ps_video = None;
            let mut ps_down = None;
            let mut ps_up = None;
            let mut ps_glass = None;
            device.CreateVertexShader(&compile_shader("vs_fullscreen", "vs_4_1")?, None, Some(&mut vs_full))?;
            device.CreateVertexShader(&compile_shader("vs_rect", "vs_4_1")?, None, Some(&mut vs_rect))?;
            device.CreatePixelShader(&compile_shader("ps_video", "ps_4_1")?, None, Some(&mut ps_video))?;
            device.CreatePixelShader(&compile_shader("ps_kawase_down", "ps_4_1")?, None, Some(&mut ps_down))?;
            device.CreatePixelShader(&compile_shader("ps_kawase_up", "ps_4_1")?, None, Some(&mut ps_up))?;
            device.CreatePixelShader(&compile_shader("ps_glass", "ps_4_1")?, None, Some(&mut ps_glass))?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<BlitParams>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut cb = None;
            device.CreateBuffer(&cb_desc, None, Some(&mut cb))?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            device.CreateSamplerState(&samp_desc, Some(&mut sampler))?;

            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0].BlendEnable = true.into();
            blend_desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
            blend_desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
            blend_desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
            blend_desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
            blend_desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
            blend_desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
            blend_desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut blend_alpha = None;
            device.CreateBlendState(&blend_desc, Some(&mut blend_alpha))?;

            let mut blend_opaque_desc = D3D11_BLEND_DESC::default();
            blend_opaque_desc.RenderTarget[0].BlendEnable = false.into();
            blend_opaque_desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut blend_opaque = None;
            device.CreateBlendState(&blend_opaque_desc, Some(&mut blend_opaque))?;

            let rast_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: false.into(),
                ..Default::default()
            };
            let mut raster = None;
            device.CreateRasterizerState(&rast_desc, Some(&mut raster))?;

            let gpu_timers = make_gpu_timers(device, 4);

            Ok(Self {
                vs_full: vs_full.unwrap(),
                vs_rect: vs_rect.unwrap(),
                ps_video: ps_video.unwrap(),
                ps_down: ps_down.unwrap(),
                ps_up: ps_up.unwrap(),
                ps_glass: ps_glass.unwrap(),
                cb: cb.unwrap(),
                sampler: sampler.unwrap(),
                blend_alpha: blend_alpha.unwrap(),
                blend_opaque: blend_opaque.unwrap(),
                raster: raster.unwrap(),
                blur: None,
                gpu_timers,
                timer_cursor: 0,
            })
        }
    }

    fn ensure_blur_targets(&mut self, device: &ID3D11Device, w: u32, h: u32) -> Result<&BlurTargets> {
        let need = self.blur.as_ref().is_none_or(|b| b.w != w || b.h != h);
        if need {
            let (half_rtv, half_srv) = make_rt(device, (w / 2).max(1), (h / 2).max(1))?;
            let (qtr_rtv, qtr_srv) = make_rt(device, (w / 4).max(1), (h / 4).max(1))?;
            let (eig_rtv, eig_srv) = make_rt(device, (w / 8).max(1), (h / 8).max(1))?;
            let (out_rtv, out_srv) = make_rt(device, (w / 4).max(1), (h / 4).max(1))?;
            self.blur = Some(BlurTargets {
                w,
                h,
                half_rtv,
                half_srv,
                qtr_rtv,
                qtr_srv,
                eig_rtv,
                eig_srv,
                out_rtv,
                out_srv,
            });
        }
        Ok(self.blur.as_ref().unwrap())
    }

    fn poll_completed_gpu_timers(&mut self, ctx: &ID3D11DeviceContext) {
        // Strict raw-vtable GetData: D3D11 returns S_FALSE (1) while GPU query is still
        // pending, which windows-rs Result<()> collapses into Ok(()). Only S_OK (0) means ready.
        unsafe fn get_data_hr<T>(
            ctx: &ID3D11DeviceContext,
            query: &ID3D11Query,
            out: &mut T,
        ) -> i32 {
            let hr: HRESULT = unsafe {
                (Interface::vtable(ctx).GetData)(
                    Interface::as_raw(ctx),
                    Interface::as_raw(query),
                    out as *mut T as *mut std::ffi::c_void,
                    std::mem::size_of::<T>() as u32,
                    D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
                )
            };
            hr.0
        }

        for slot in &mut self.gpu_timers {
            if !slot.in_flight {
                continue;
            }
            unsafe {
                let mut disjoint_data = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
                let hr_d = get_data_hr(ctx, &slot.disjoint, &mut disjoint_data);
                if hr_d == 1 {
                    continue;
                }
                if hr_d < 0 {
                    slot.in_flight = false;
                    continue;
                }
                let mut t_start: u64 = 0;
                let mut t_end: u64 = 0;
                let hr_s = get_data_hr(ctx, &slot.start, &mut t_start);
                let hr_e = get_data_hr(ctx, &slot.end, &mut t_end);
                if hr_s == 0 && hr_e == 0 {
                    slot.in_flight = false;
                    if !disjoint_data.Disjoint.as_bool() && disjoint_data.Frequency > 0 && t_end >= t_start {
                        let us = ((t_end - t_start) as f64 / disjoint_data.Frequency as f64) * 1_000_000.0;
                        push_bounded(&BLUR_GPU_US, us);
                    }
                } else if hr_s < 0 || hr_e < 0 {
                    slot.in_flight = false;
                }
            }
        }
    }

    fn write_cb(&self, ctx: &ID3D11DeviceContext, params: &BlitParams) -> Result<()> {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .context("Map video layer CB")?;
            std::ptr::copy_nonoverlapping(params, mapped.pData as *mut BlitParams, 1);
            ctx.Unmap(&self.cb, 0);
        }
        Ok(())
    }

    /// Returns `true` if a newly published video frame was swapped in for this draw.
    pub(crate) fn render(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        main_rtv: &ID3D11RenderTargetView,
        vp_w: f32,
        vp_h: f32,
        frame: &VideoFrameState,
    ) -> Result<bool> {
        self.poll_completed_gpu_timers(ctx);

        let (maybe_srv, switched) = (frame.acquire_frame)();
        let Some(video_srv) = maybe_srv else {
            return Ok(false);
        };

        let vw = frame.video_rect[2].max(1.0) as u32;
        let vh = frame.video_rect[3].max(1.0) as u32;

        // 1. Composite crisp video frame onto main GPUI render target first
        unsafe {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: vp_w,
                Height: vp_h,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.OMSetRenderTargets(Some(&[Some(main_rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.RSSetState(&self.raster);
            ctx.OMSetBlendState(&self.blend_alpha, None, u32::MAX);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&self.vs_rect, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));

            self.write_cb(
                ctx,
                &BlitParams {
                    viewport: [vp_w, vp_h],
                    tex_size: [vw as f32, vh as f32],
                    rect: frame.video_rect,
                    video_rect: frame.video_rect,
                    radius: frame.video_radius,
                    blur_offset: 0.0,
                    _pad: [0.0; 2],
                    tint: [0.0; 4],
                    border: [0.0; 4],
                    material_params: [1.0, 0.0, 0.0, 0.0],
                },
            )?;
            ctx.PSSetShader(&self.ps_video, None);
            ctx.PSSetShaderResources(0, Some(&[Some(video_srv.clone())]));
            ctx.Draw(4, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }

        // 2. Only run Dual-Kawase blur + ps_glass composite when glass HUD rects exist!
        if !frame.blur_rects.is_empty() {
            let cpu_t0 = std::time::Instant::now();
            self.ensure_blur_targets(device, vw, vh)?;

            let active_timer = if !self.gpu_timers.is_empty() {
                let idx = self.timer_cursor % self.gpu_timers.len();
                if !self.gpu_timers[idx].in_flight {
                    self.timer_cursor = self.timer_cursor.wrapping_add(1);
                    Some(idx)
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(ti) = active_timer {
                unsafe {
                    ctx.Begin(&self.gpu_timers[ti].disjoint);
                    ctx.End(&self.gpu_timers[ti].start);
                }
            }

            let b = self.blur.as_ref().unwrap();
            let w2 = (vw / 2).max(1);
            let h2 = (vh / 2).max(1);
            let w4 = (vw / 4).max(1);
            let h4 = (vh / 4).max(1);
            let w8 = (vw / 8).max(1);
            let h8 = (vh / 8).max(1);

            // (dst_rtv, src_srv, src_w, src_h, dst_w, dst_h, is_down, offset)
            let passes: [(ID3D11RenderTargetView, ID3D11ShaderResourceView, u32, u32, u32, u32, bool, f32); 4] = [
                (b.half_rtv.clone(), video_srv, vw, vh, w2, h2, true, 1.5),
                (b.qtr_rtv.clone(), b.half_srv.clone(), w2, h2, w4, h4, true, 2.0),
                (b.eig_rtv.clone(), b.qtr_srv.clone(), w4, h4, w8, h8, true, 2.5),
                // Fixed: upsample pass uses true source texture size (w8, h8)!
                (b.out_rtv.clone(), b.eig_srv.clone(), w8, h8, w4, h4, false, 2.0),
            ];

            unsafe {
                ctx.IASetInputLayout(None);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                ctx.VSSetShader(&self.vs_full, None);
                ctx.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
                ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
                ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
                ctx.RSSetState(&self.raster);
                ctx.OMSetBlendState(&self.blend_opaque, None, u32::MAX);

                for (rtv, srv, sw, sh, dw, dh, down, offset) in passes {
                    let vp = D3D11_VIEWPORT {
                        TopLeftX: 0.0,
                        TopLeftY: 0.0,
                        Width: dw as f32,
                        Height: dh as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    };
                    self.write_cb(
                        ctx,
                        &BlitParams {
                            viewport: [dw as f32, dh as f32],
                            tex_size: [sw as f32, sh as f32],
                            rect: [0.0, 0.0, dw as f32, dh as f32],
                            video_rect: frame.video_rect,
                            radius: 0.0,
                            blur_offset: offset,
                            _pad: [0.0; 2],
                            tint: [0.0; 4],
                            border: [0.0; 4],
                            material_params: [1.0, 0.0, 0.0, 0.0],
                        },
                    )?;
                    ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None);
                    ctx.RSSetViewports(Some(&[vp]));
                    ctx.PSSetShader(if down { &self.ps_down } else { &self.ps_up }, None);
                    ctx.PSSetShaderResources(0, Some(&[Some(srv)]));
                    ctx.Draw(4, 0);
                    ctx.PSSetShaderResources(0, Some(&[None]));
                }

                // Composite all glass rectangles (included inside BOTH CPU and GPU timers!)
                let main_vp = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: vp_w,
                    Height: vp_h,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.OMSetRenderTargets(Some(&[Some(main_rtv.clone())]), None);
                ctx.RSSetViewports(Some(&[main_vp]));
                ctx.OMSetBlendState(&self.blend_alpha, None, u32::MAX);
                ctx.VSSetShader(&self.vs_rect, None);
                ctx.PSSetShader(&self.ps_glass, None);
                ctx.PSSetShaderResources(0, Some(&[Some(b.out_srv.clone())]));
                for g in &frame.blur_rects {
                    self.write_cb(
                        ctx,
                        &BlitParams {
                            viewport: [vp_w, vp_h],
                            tex_size: [w4 as f32, h4 as f32],
                            rect: g.rect,
                            video_rect: frame.video_rect,
                            radius: g.radius,
                            blur_offset: 0.0,
                            _pad: [0.0; 2],
                            tint: g.tint,
                            border: g.border,
                            material_params: g.material_params,
                        },
                    )?;
                    ctx.Draw(4, 0);
                }
                ctx.PSSetShaderResources(0, Some(&[None]));
            }

            if let Some(ti) = active_timer {
                unsafe {
                    ctx.End(&self.gpu_timers[ti].end);
                    ctx.End(&self.gpu_timers[ti].disjoint);
                }
                self.gpu_timers[ti].in_flight = true;
            }
            push_bounded(&BLUR_CPU_US, cpu_t0.elapsed().as_secs_f64() * 1_000_000.0);
        }

        unsafe { ctx.ClearState() };
        Ok(switched)
    }
}
