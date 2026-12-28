//! Dynamic FFI bindings for `libmpv-2.dll` (`MPV_RENDER_API_TYPE_D3D11` + `gpu-next`).

use anyhow::{Context, Result, bail};
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::Arc;

pub const MPV_FORMAT_NONE: c_int = 0;
pub const MPV_FORMAT_STRING: c_int = 1;
pub const MPV_FORMAT_FLAG: c_int = 3;
pub const MPV_FORMAT_INT64: c_int = 4;
pub const MPV_FORMAT_DOUBLE: c_int = 5;
pub const MPV_FORMAT_NODE_MAP: c_int = 8;

#[repr(C)]
#[derive(Clone, Copy)]
pub union MpvNodeUnion {
    pub string: *mut c_char,
    pub flag: c_int,
    pub int64: i64,
    pub double_: f64,
    pub list: *mut MpvNodeList,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MpvNode {
    pub u: MpvNodeUnion,
    pub format: c_int,
}

#[repr(C)]
pub struct MpvNodeList {
    pub num: c_int,
    pub values: *mut MpvNode,
    pub keys: *mut *mut c_char,
}

pub const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub const MPV_RENDER_PARAM_NEXT_FRAME_INFO: c_int = 11;
/// Matches upstream `include/mpv/render.h` (`MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12`).
pub const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
pub const MPV_RENDER_PARAM_D3D11_INIT_PARAMS: c_int = 21;
pub const MPV_RENDER_PARAM_D3D11_FBO: c_int = 22;
pub const MPV_RENDER_PARAM_RENDERER: c_int = 23;

pub const MPV_RENDER_API_TYPE_D3D11: &[u8] = b"d3d11\0";
pub const MPV_RENDER_RENDERER_GPU_NEXT: &[u8] = b"gpu-next\0";
pub const MPV_RENDER_RENDERER_GPU: &[u8] = b"gpu\0";

#[repr(C)]
pub struct MpvRenderParam {
    pub param_type: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvD3d11InitParams {
    pub device: *mut c_void,
}

#[repr(C)]
pub struct MpvD3d11Fbo {
    pub tex: *mut c_void,
}

pub type MpvRenderUpdateFn = Option<unsafe extern "C" fn(ctx: *mut c_void)>;

type FnCreate = unsafe extern "C" fn() -> *mut c_void;
type FnInitialize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTerminateDestroy = unsafe extern "C" fn(*mut c_void);
type FnSetOptionString = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnSetPropertyString = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnGetPropertyString = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FnGetProperty = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnCommand = unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int;
type FnCommandNode = unsafe extern "C" fn(*mut c_void, *mut MpvNode, *mut MpvNode) -> c_int;
type FnFreeNodeContents = unsafe extern "C" fn(*mut MpvNode);
type FnErrorString = unsafe extern "C" fn(c_int) -> *const c_char;
type FnRenderContextCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderContextFree = unsafe extern "C" fn(*mut c_void);
type FnRenderContextSetUpdateCallback =
    unsafe extern "C" fn(*mut c_void, MpvRenderUpdateFn, *mut c_void);
type FnRenderContextUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnRenderContextRender = unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderContextReportSwap = unsafe extern "C" fn(*mut c_void);

pub struct MpvApi {
    _lib: Library,
    create: FnCreate,
    initialize: FnInitialize,
    terminate_destroy: FnTerminateDestroy,
    set_option_string: FnSetOptionString,
    set_property_string: FnSetPropertyString,
    get_property_string: FnGetPropertyString,
    get_property: FnGetProperty,
    free: FnFree,
    command: FnCommand,
    command_node: FnCommandNode,
    free_node_contents: FnFreeNodeContents,
    error_string: FnErrorString,
    render_context_create: FnRenderContextCreate,
    render_context_free: FnRenderContextFree,
    render_context_set_update_callback: FnRenderContextSetUpdateCallback,
    render_context_update: FnRenderContextUpdate,
    render_context_render: FnRenderContextRender,
    render_context_report_swap: FnRenderContextReportSwap,
}

unsafe impl Send for MpvApi {}
unsafe impl Sync for MpvApi {}

impl MpvApi {
    pub fn load(dll_path: &Path) -> Result<Self> {
        unsafe {
            let lib = Library::new(dll_path)
                .with_context(|| format!("Loading libmpv from {}", dll_path.display()))?;
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let s: Symbol<$ty> = lib.get($name).with_context(|| {
                        format!("Missing symbol {:?}", std::str::from_utf8($name))
                    })?;
                    *s
                }};
            }
            Ok(Self {
                create: sym!(b"mpv_create\0", FnCreate),
                initialize: sym!(b"mpv_initialize\0", FnInitialize),
                terminate_destroy: sym!(b"mpv_terminate_destroy\0", FnTerminateDestroy),
                set_option_string: sym!(b"mpv_set_option_string\0", FnSetOptionString),
                set_property_string: sym!(b"mpv_set_property_string\0", FnSetPropertyString),
                get_property_string: sym!(b"mpv_get_property_string\0", FnGetPropertyString),
                get_property: sym!(b"mpv_get_property\0", FnGetProperty),
                free: sym!(b"mpv_free\0", FnFree),
                command: sym!(b"mpv_command\0", FnCommand),
                command_node: sym!(b"mpv_command_node\0", FnCommandNode),
                free_node_contents: sym!(b"mpv_free_node_contents\0", FnFreeNodeContents),
                error_string: sym!(b"mpv_error_string\0", FnErrorString),
                render_context_create: sym!(b"mpv_render_context_create\0", FnRenderContextCreate),
                render_context_free: sym!(b"mpv_render_context_free\0", FnRenderContextFree),
                render_context_set_update_callback: sym!(
                    b"mpv_render_context_set_update_callback\0",
                    FnRenderContextSetUpdateCallback
                ),
                render_context_update: sym!(b"mpv_render_context_update\0", FnRenderContextUpdate),
                render_context_render: sym!(b"mpv_render_context_render\0", FnRenderContextRender),
                render_context_report_swap: sym!(
                    b"mpv_render_context_report_swap\0",
                    FnRenderContextReportSwap
                ),
                _lib: lib,
            })
        }
    }

    pub fn err_str(&self, code: c_int) -> String {
        unsafe {
            let p = (self.error_string)(code);
            if p.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

pub struct MpvHandle {
    api: Arc<MpvApi>,
    ptr: *mut c_void,
}

unsafe impl Send for MpvHandle {}
unsafe impl Sync for MpvHandle {}

impl MpvHandle {
    pub fn new(api: Arc<MpvApi>) -> Result<Self> {
        let ptr = unsafe { (api.create)() };
        if ptr.is_null() {
            bail!("mpv_create returned null");
        }
        Ok(Self { api, ptr })
    }

    pub fn raw(&self) -> *mut c_void {
        self.ptr
    }

    pub fn set_option_string(&self, name: &str, value: &str) -> Result<()> {
        let cn = CString::new(name)?;
        let cv = CString::new(value)?;
        let rc = unsafe { (self.api.set_option_string)(self.ptr, cn.as_ptr(), cv.as_ptr()) };
        if rc < 0 {
            bail!(
                "mpv_set_option_string({name}={value}): {}",
                self.api.err_str(rc)
            );
        }
        Ok(())
    }

    pub fn initialize(&self) -> Result<()> {
        let rc = unsafe { (self.api.initialize)(self.ptr) };
        if rc < 0 {
            bail!("mpv_initialize: {}", self.api.err_str(rc));
        }
        Ok(())
    }

    pub fn set_property_string(&self, name: &str, value: &str) -> Result<()> {
        let cn = CString::new(name)?;
        let cv = CString::new(value)?;
        let rc = unsafe { (self.api.set_property_string)(self.ptr, cn.as_ptr(), cv.as_ptr()) };
        if rc < 0 {
            bail!(
                "mpv_set_property_string({name}={value}): {}",
                self.api.err_str(rc)
            );
        }
        Ok(())
    }

    pub fn get_property_string(&self, name: &str) -> Option<String> {
        let cn = CString::new(name).ok()?;
        let p = unsafe { (self.api.get_property_string)(self.ptr, cn.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() };
        unsafe { (self.api.free)(p as *mut c_void) };
        Some(s)
    }

    pub fn get_property_i64(&self, name: &str) -> Option<i64> {
        let cn = CString::new(name).ok()?;
        let mut val: i64 = 0;
        let rc = unsafe {
            (self.api.get_property)(
                self.ptr,
                cn.as_ptr(),
                MPV_FORMAT_INT64,
                &mut val as *mut i64 as *mut c_void,
            )
        };
        if rc == 0 { Some(val) } else { None }
    }

    pub fn get_property_f64(&self, name: &str) -> Option<f64> {
        let cn = CString::new(name).ok()?;
        let mut val: f64 = 0.0;
        let rc = unsafe {
            (self.api.get_property)(
                self.ptr,
                cn.as_ptr(),
                MPV_FORMAT_DOUBLE,
                &mut val as *mut f64 as *mut c_void,
            )
        };
        if rc == 0 { Some(val) } else { None }
    }

    pub fn command(&self, args: &[&str]) -> Result<()> {
        let cargs: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<std::result::Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.api.command)(self.ptr, ptrs.as_ptr()) };
        if rc < 0 {
            bail!("mpv_command({args:?}): {}", self.api.err_str(rc));
        }
        Ok(())
    }

    /// Sends an `osd-overlay` (`format=ass-events` or `format=none`) command via `mpv_command_node`.
    /// Completely independent of `sid` and `secondary-sid` subtitle slots.
    pub fn set_osd_overlay(&self, id: i64, res_x: i64, res_y: i64, ass_events: &str) -> Result<()> {
        let format_str = if ass_events.is_empty() {
            "none"
        } else {
            "ass-events"
        };
        let k_name = CString::new("name")?;
        let k_id = CString::new("id")?;
        let k_format = CString::new("format")?;
        let k_data = CString::new("data")?;
        let k_res_x = CString::new("res_x")?;
        let k_res_y = CString::new("res_y")?;

        let v_name = CString::new("osd-overlay")?;
        let v_format = CString::new(format_str)?;
        let v_data = CString::new(ass_events)?;

        let mut keys = [
            k_name.as_ptr() as *mut c_char,
            k_id.as_ptr() as *mut c_char,
            k_format.as_ptr() as *mut c_char,
            k_data.as_ptr() as *mut c_char,
            k_res_x.as_ptr() as *mut c_char,
            k_res_y.as_ptr() as *mut c_char,
        ];
        let mut values = [
            MpvNode {
                u: MpvNodeUnion {
                    string: v_name.as_ptr() as *mut c_char,
                },
                format: MPV_FORMAT_STRING,
            },
            MpvNode {
                u: MpvNodeUnion { int64: id },
                format: MPV_FORMAT_INT64,
            },
            MpvNode {
                u: MpvNodeUnion {
                    string: v_format.as_ptr() as *mut c_char,
                },
                format: MPV_FORMAT_STRING,
            },
            MpvNode {
                u: MpvNodeUnion {
                    string: v_data.as_ptr() as *mut c_char,
                },
                format: MPV_FORMAT_STRING,
            },
            MpvNode {
                u: MpvNodeUnion { int64: res_x },
                format: MPV_FORMAT_INT64,
            },
            MpvNode {
                u: MpvNodeUnion { int64: res_y },
                format: MPV_FORMAT_INT64,
            },
        ];
        let mut list = MpvNodeList {
            num: values.len() as c_int,
            values: values.as_mut_ptr(),
            keys: keys.as_mut_ptr(),
        };
        let mut args_node = MpvNode {
            u: MpvNodeUnion {
                list: &mut list as *mut MpvNodeList,
            },
            format: MPV_FORMAT_NODE_MAP,
        };
        let mut result_node = MpvNode {
            u: MpvNodeUnion { int64: 0 },
            format: MPV_FORMAT_NONE,
        };
        let rc = unsafe { (self.api.command_node)(self.ptr, &mut args_node, &mut result_node) };
        unsafe { (self.api.free_node_contents)(&mut result_node) };
        if rc < 0 {
            bail!("mpv_command_node(osd-overlay): {}", self.api.err_str(rc));
        }
        Ok(())
    }

    /// Captures a screenshot via mpv (`video` for pure video frame, `window` for
    /// video + subtitles + `osd-overlay` danmaku, falling back to `subtitles` if needed).
    pub fn screenshot_to_file(&self, path: &Path, include_subtitles: bool) -> Result<()> {
        let path_str = path.to_string_lossy();
        if !include_subtitles {
            return self.command(&["screenshot-to-file", &path_str, "video"]);
        }
        self.command(&["screenshot-to-file", &path_str, "window"])
            .or_else(|_| self.command(&["screenshot-to-file", &path_str, "subtitles"]))
    }
}

impl Drop for MpvHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.api.terminate_destroy)(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

pub struct MpvRenderContext {
    api: Arc<MpvApi>,
    ptr: *mut c_void,
}

unsafe impl Send for MpvRenderContext {}
unsafe impl Sync for MpvRenderContext {}

impl MpvRenderContext {
    pub fn create_d3d11_gpu_next(
        api: Arc<MpvApi>,
        mpv: &MpvHandle,
        d3d11_device_raw: *mut c_void,
        renderer: &[u8],
    ) -> Result<Self> {
        let mut init_params = MpvD3d11InitParams {
            device: d3d11_device_raw,
        };
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: MPV_RENDER_API_TYPE_D3D11.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_D3D11_INIT_PARAMS,
                data: &mut init_params as *mut _ as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_RENDERER,
                data: renderer.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut ctx: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.render_context_create)(&mut ctx, mpv.raw(), params.as_mut_ptr()) };
        if rc < 0 {
            bail!(
                "mpv_render_context_create(d3d11, {}): {}",
                String::from_utf8_lossy(renderer).trim_end_matches('\0'),
                api.err_str(rc)
            );
        }
        Ok(Self { api, ptr: ctx })
    }

    /// # Safety
    /// `ctx` must remain valid for the entire lifetime during which mpv may invoke `cb`
    /// (until `set_update_callback(None, ptr::null_mut())` or dropping this render context).
    pub unsafe fn set_update_callback(&self, cb: MpvRenderUpdateFn, ctx: *mut c_void) {
        unsafe { (self.api.render_context_set_update_callback)(self.ptr, cb, ctx) };
    }

    pub fn update(&self) -> u64 {
        unsafe { (self.api.render_context_update)(self.ptr) }
    }

    pub fn render_d3d11(&self, tex_raw: *mut c_void, block_for_target_time: bool) -> Result<()> {
        let mut fbo = MpvD3d11Fbo { tex: tex_raw };
        let mut block: c_int = if block_for_target_time { 1 } else { 0 };
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_D3D11_FBO,
                data: &mut fbo as *mut _ as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: &mut block as *mut _ as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let rc = unsafe { (self.api.render_context_render)(self.ptr, params.as_mut_ptr()) };
        if rc < 0 {
            bail!("mpv_render_context_render: {}", self.api.err_str(rc));
        }
        Ok(())
    }

    pub fn report_swap(&self) {
        unsafe { (self.api.render_context_report_swap)(self.ptr) };
    }
}

impl Drop for MpvRenderContext {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.api.render_context_free)(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_for_target_time_matches_upstream_render_h() {
        assert_eq!(MPV_RENDER_PARAM_NEXT_FRAME_INFO, 11);
        assert_eq!(MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, 12);
    }
}
