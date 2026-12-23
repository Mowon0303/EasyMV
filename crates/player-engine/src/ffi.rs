#![allow(non_camel_case_types, dead_code)]

use libloading::{Library, Symbol};
use std::ffi::{c_char, c_double, c_int, c_void};
use std::path::{Path, PathBuf};
use thiserror::Error;

pub enum mpv_handle {}
pub enum mpv_render_context {}

// mpv_format (include/mpv/client.h)
pub const MPV_FORMAT_NONE: c_int = 0;
pub const MPV_FORMAT_STRING: c_int = 1;
pub const MPV_FORMAT_OSD_STRING: c_int = 2;
pub const MPV_FORMAT_FLAG: c_int = 3;
pub const MPV_FORMAT_INT64: c_int = 4;
pub const MPV_FORMAT_DOUBLE: c_int = 5;
pub const MPV_FORMAT_NODE: c_int = 6;

// mpv_event_id (include/mpv/client.h)
pub const MPV_EVENT_NONE: c_int = 0;
pub const MPV_EVENT_SHUTDOWN: c_int = 1;
pub const MPV_EVENT_LOG_MESSAGE: c_int = 2;
pub const MPV_EVENT_GET_PROPERTY_REPLY: c_int = 3;
pub const MPV_EVENT_SET_PROPERTY_REPLY: c_int = 4;
pub const MPV_EVENT_COMMAND_REPLY: c_int = 5;
pub const MPV_EVENT_START_FILE: c_int = 6;
pub const MPV_EVENT_END_FILE: c_int = 7;
pub const MPV_EVENT_FILE_LOADED: c_int = 8;
pub const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

// mpv_render_param_type (include/mpv/render.h)
pub const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
pub const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;

pub const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;

#[repr(C)]
pub struct mpv_event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_render_param {
    pub type_: c_int,
    pub data: *mut c_void,
}

pub type GetProcAddressFn =
    unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char) -> *mut c_void;

#[repr(C)]
pub struct mpv_opengl_init_params {
    pub get_proc_address: GetProcAddressFn,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub struct mpv_opengl_fbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

pub type WakeupCallbackFn = unsafe extern "C" fn(d: *mut c_void);

#[derive(Debug, Error)]
pub enum MpvLoadError {
    #[error("无法加载 libmpv-2.dll（已搜索程序目录、vendor/mpv 及系统 PATH）: {0}")]
    LibraryNotFound(String),
    #[error("libmpv-2.dll 缺少导出符号 {0}: {1}")]
    MissingSymbol(&'static str, String),
}

pub struct MpvApi {
    _lib: Library,
    pub loaded_path: PathBuf,
    pub create: unsafe extern "C" fn() -> *mut mpv_handle,
    pub initialize: unsafe extern "C" fn(*mut mpv_handle) -> c_int,
    pub terminate_destroy: unsafe extern "C" fn(*mut mpv_handle),
    pub set_option_string:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    pub command: unsafe extern "C" fn(*mut mpv_handle, *mut *const c_char) -> c_int,
    pub command_async: unsafe extern "C" fn(*mut mpv_handle, u64, *mut *const c_char) -> c_int,
    pub set_property:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int,
    pub set_property_async:
        unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, c_int, *mut c_void) -> c_int,
    pub set_property_string:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    pub observe_property:
        unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, c_int) -> c_int,
    pub wait_event: unsafe extern "C" fn(*mut mpv_handle, c_double) -> *mut mpv_event,
    pub set_wakeup_callback:
        unsafe extern "C" fn(*mut mpv_handle, Option<WakeupCallbackFn>, *mut c_void),
    pub error_string: unsafe extern "C" fn(c_int) -> *const c_char,

    // Render API
    pub render_context_create: unsafe extern "C" fn(
        *mut *mut mpv_render_context,
        *mut mpv_handle,
        *mut mpv_render_param,
    ) -> c_int,
    pub render_context_set_update_callback:
        unsafe extern "C" fn(*mut mpv_render_context, Option<WakeupCallbackFn>, *mut c_void),
    pub render_context_update: unsafe extern "C" fn(*mut mpv_render_context) -> u64,
    pub render_context_render:
        unsafe extern "C" fn(*mut mpv_render_context, *mut mpv_render_param) -> c_int,
    pub render_context_report_swap: unsafe extern "C" fn(*mut mpv_render_context),
    pub render_context_free: unsafe extern "C" fn(*mut mpv_render_context),
}

// Function pointers and Library handle are thread-safe to share via Arc.
unsafe impl Send for MpvApi {}
unsafe impl Sync for MpvApi {}

impl MpvApi {
    /// Locate and dynamically load `libmpv-2.dll` (works identically on GNU and MSVC toolchains).
    pub fn load() -> Result<Self, MpvLoadError> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("libmpv-2.dll"));
                candidates.push(dir.join("mpv-2.dll"));
                // Dev cargo run path: target/debug/EasyMV.exe -> ../../vendor/mpv/libmpv-2.dll
                if let Some(target_dir) = dir.parent() {
                    if let Some(root) = target_dir.parent() {
                        candidates.push(root.join("vendor").join("mpv").join("libmpv-2.dll"));
                    }
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("libmpv-2.dll"));
            candidates.push(cwd.join("vendor").join("mpv").join("libmpv-2.dll"));
        }
        candidates.push(PathBuf::from("libmpv-2.dll"));

        let mut last_err = String::new();
        for path in candidates {
            if path.is_absolute() && !Path::new(&path).exists() {
                continue;
            }
            match unsafe { Library::new(&path) } {
                Ok(lib) => return Self::from_library(lib, path),
                Err(e) => last_err = format!("{} ({})", path.display(), e),
            }
        }

        Err(MpvLoadError::LibraryNotFound(last_err))
    }

    fn from_library(lib: Library, loaded_path: PathBuf) -> Result<Self, MpvLoadError> {
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let s: Symbol<$ty> = unsafe {
                    lib.get(concat!($name, "\0").as_bytes())
                        .map_err(|e| MpvLoadError::MissingSymbol($name, e.to_string()))?
                };
                *s
            }};
        }

        Ok(Self {
            create: sym!("mpv_create", unsafe extern "C" fn() -> *mut mpv_handle),
            initialize: sym!("mpv_initialize", unsafe extern "C" fn(*mut mpv_handle) -> c_int),
            terminate_destroy: sym!("mpv_terminate_destroy", unsafe extern "C" fn(*mut mpv_handle)),
            set_option_string: sym!(
                "mpv_set_option_string",
                unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int
            ),
            command: sym!(
                "mpv_command",
                unsafe extern "C" fn(*mut mpv_handle, *mut *const c_char) -> c_int
            ),
            command_async: sym!(
                "mpv_command_async",
                unsafe extern "C" fn(*mut mpv_handle, u64, *mut *const c_char) -> c_int
            ),
            set_property: sym!(
                "mpv_set_property",
                unsafe extern "C" fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int
            ),
            set_property_async: sym!(
                "mpv_set_property_async",
                unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, c_int, *mut c_void) -> c_int
            ),
            set_property_string: sym!(
                "mpv_set_property_string",
                unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int
            ),
            observe_property: sym!(
                "mpv_observe_property",
                unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, c_int) -> c_int
            ),
            wait_event: sym!(
                "mpv_wait_event",
                unsafe extern "C" fn(*mut mpv_handle, c_double) -> *mut mpv_event
            ),
            set_wakeup_callback: sym!(
                "mpv_set_wakeup_callback",
                unsafe extern "C" fn(*mut mpv_handle, Option<WakeupCallbackFn>, *mut c_void)
            ),
            error_string: sym!("mpv_error_string", unsafe extern "C" fn(c_int) -> *const c_char),
            render_context_create: sym!(
                "mpv_render_context_create",
                unsafe extern "C" fn(
                    *mut *mut mpv_render_context,
                    *mut mpv_handle,
                    *mut mpv_render_param,
                ) -> c_int
            ),
            render_context_set_update_callback: sym!(
                "mpv_render_context_set_update_callback",
                unsafe extern "C" fn(*mut mpv_render_context, Option<WakeupCallbackFn>, *mut c_void)
            ),
            render_context_update: sym!(
                "mpv_render_context_update",
                unsafe extern "C" fn(*mut mpv_render_context) -> u64
            ),
            render_context_render: sym!(
                "mpv_render_context_render",
                unsafe extern "C" fn(*mut mpv_render_context, *mut mpv_render_param) -> c_int
            ),
            render_context_report_swap: sym!(
                "mpv_render_context_report_swap",
                unsafe extern "C" fn(*mut mpv_render_context)
            ),
            render_context_free: sym!(
                "mpv_render_context_free",
                unsafe extern "C" fn(*mut mpv_render_context)
            ),
            _lib: lib,
            loaded_path,
        })
    }
}
