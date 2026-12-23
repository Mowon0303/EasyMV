use crate::ffi::{
    self, mpv_handle, mpv_opengl_fbo, mpv_opengl_init_params, mpv_render_context, mpv_render_param,
    MpvApi,
};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use thiserror::Error;
use tracing::{debug, warn};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("mpv_create 返回空指针")]
    CreateFailed,
    #[error("mpv 调用失败 ({0}): {1}")]
    MpvError(c_int, String),
    #[error("字符串包含非法空字节")]
    InvalidString,
}

#[derive(Debug, Clone)]
pub enum MpvEvent {
    FileLoaded,
    EndFile,
    Paused(bool),
    Position(f64),
    Duration(f64),
    EofReached(bool),
    VideoWidth(u32),
    VideoHeight(u32),
    MediaTitle(String),
    Speed(f64),
}

// Property observation userdata IDs
const OBS_PAUSE: u64 = 1;
const OBS_TIME_POS: u64 = 2;
const OBS_DURATION: u64 = 3;
const OBS_EOF: u64 = 4;
const OBS_VID_W: u64 = 5;
const OBS_VID_H: u64 = 6;
const OBS_TITLE: u64 = 7;
const OBS_SPEED: u64 = 8;

type BoxedCallback = Box<dyn Fn() + Send + Sync>;

unsafe extern "C" fn trampoline_callback(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let cb = &*(data as *const BoxedCallback);
    cb();
}

unsafe extern "C" fn gl_get_proc_trampoline(
    ctx: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let loader = &*(ctx as *const Box<dyn Fn(&CStr) -> *const c_void>);
    let cstr = CStr::from_ptr(name);
    loader(cstr) as *mut c_void
}

/// Safe wrapper around one `libmpv` instance + its OpenGL `mpv_render_context`.
/// Multiple instances can run concurrently in the same process for split-screen dual video playback!
pub struct MpvInstance {
    api: Arc<MpvApi>,
    handle: *mut mpv_handle,
    render_ctx: *mut mpv_render_context,
    wakeup_cb: *mut BoxedCallback,
    render_cb: *mut BoxedCallback,
}

impl MpvInstance {
    pub fn new(
        api: Arc<MpvApi>,
        on_wakeup: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, EngineError> {
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err(EngineError::CreateFailed);
        }

        let mut inst = Self {
            api,
            handle,
            render_ctx: ptr::null_mut(),
            wakeup_cb: ptr::null_mut(),
            render_cb: ptr::null_mut(),
        };

        // Configure optimal Windows low-latency hardware-accelerated video playback
        let options = [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("keep-open", "yes"),
            ("hr-seek", "yes"),
            ("osd-level", "0"),
            ("audio-pitch-correction", "yes"),
            ("sub-auto", "fuzzy"),
            ("tone-mapping", "spline"),
            ("video-sync", "audio"),
            ("idle", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("screenshot-format", "png"),
            ("screenshot-directory", "~~desktop/"),
        ];

        for (k, v) in options {
            if let Err(e) = inst.set_option_str(k, v) {
                warn!("mpv option {k}={v} ignored: {e}");
            }
        }

        let rc = unsafe { (inst.api.initialize)(inst.handle) };
        if rc < 0 {
            return Err(inst.err(rc));
        }

        // Observe reactive properties so UI stays perfectly in sync
        inst.observe(OBS_PAUSE, "pause", ffi::MPV_FORMAT_FLAG)?;
        inst.observe(OBS_TIME_POS, "time-pos", ffi::MPV_FORMAT_DOUBLE)?;
        inst.observe(OBS_DURATION, "duration", ffi::MPV_FORMAT_DOUBLE)?;
        inst.observe(OBS_EOF, "eof-reached", ffi::MPV_FORMAT_FLAG)?;
        inst.observe(OBS_VID_W, "video-params/w", ffi::MPV_FORMAT_INT64)?;
        inst.observe(OBS_VID_H, "video-params/h", ffi::MPV_FORMAT_INT64)?;
        inst.observe(OBS_TITLE, "media-title", ffi::MPV_FORMAT_STRING)?;
        inst.observe(OBS_SPEED, "speed", ffi::MPV_FORMAT_DOUBLE)?;

        let boxed: Box<BoxedCallback> = Box::new(Box::new(on_wakeup));
        inst.wakeup_cb = Box::into_raw(boxed);
        unsafe {
            (inst.api.set_wakeup_callback)(
                inst.handle,
                Some(trampoline_callback),
                inst.wakeup_cb as *mut c_void,
            );
        }

        Ok(inst)
    }

    /// Initialize OpenGL Render Context while the OpenGL context is current on this thread!
    pub fn init_opengl(
        &mut self,
        get_proc_address: impl Fn(&CStr) -> *const c_void + 'static,
        on_render_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), EngineError> {
        let loader_box: Box<Box<dyn Fn(&CStr) -> *const c_void>> =
            Box::new(Box::new(get_proc_address));
        let loader_ptr = Box::into_raw(loader_box);

        let api_type = CString::new("opengl").unwrap();
        let mut gl_init = mpv_opengl_init_params {
            get_proc_address: gl_get_proc_trampoline,
            get_proc_address_ctx: loader_ptr as *mut c_void,
        };

        let mut params = [
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut gl_init as *mut mpv_opengl_init_params) as *mut c_void,
            },
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        let mut ctx: *mut mpv_render_context = ptr::null_mut();
        let rc = unsafe { (self.api.render_context_create)(&mut ctx, self.handle, params.as_mut_ptr()) };

        // `get_proc_address` is only called synchronously inside `mpv_render_context_create`.
        unsafe {
            drop(Box::from_raw(loader_ptr));
        }

        if rc < 0 {
            return Err(self.err(rc));
        }

        self.render_ctx = ctx;

        let boxed: Box<BoxedCallback> = Box::new(Box::new(on_render_update));
        self.render_cb = Box::into_raw(boxed);
        unsafe {
            (self.api.render_context_set_update_callback)(
                self.render_ctx,
                Some(trampoline_callback),
                self.render_cb as *mut c_void,
            );
        }

        Ok(())
    }

    pub fn has_new_frame(&self) -> bool {
        if self.render_ctx.is_null() {
            return false;
        }
        let flags = unsafe { (self.api.render_context_update)(self.render_ctx) };
        (flags & ffi::MPV_RENDER_UPDATE_FRAME) != 0
    }

    /// Render the latest decoded video frame directly into the provided OpenGL FBO.
    pub fn render_to_fbo(&self, fbo_id: i32, width: i32, height: i32) {
        if self.render_ctx.is_null() || width <= 0 || height <= 0 {
            return;
        }
        let mut fbo = mpv_opengl_fbo {
            fbo: fbo_id,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip_y: c_int = 1;
        let mut block: c_int = 0;

        let mut params = [
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut fbo as *mut mpv_opengl_fbo) as *mut c_void,
            },
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut c_int) as *mut c_void,
            },
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block as *mut c_int) as *mut c_void,
            },
            mpv_render_param {
                type_: ffi::MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        unsafe {
            (self.api.render_context_render)(self.render_ctx, params.as_mut_ptr());
        }
    }

    pub fn report_swap(&self) {
        if !self.render_ctx.is_null() {
            unsafe {
                (self.api.render_context_report_swap)(self.render_ctx);
            }
        }
    }

    /// Drain all pending mpv events without blocking.
    pub fn drain_events(&self) -> Vec<MpvEvent> {
        let mut out = Vec::new();
        loop {
            let ev_ptr = unsafe { (self.api.wait_event)(self.handle, 0.0) };
            if ev_ptr.is_null() {
                break;
            }
            let ev = unsafe { &*ev_ptr };
            match ev.event_id {
                ffi::MPV_EVENT_NONE => break,
                ffi::MPV_EVENT_FILE_LOADED => out.push(MpvEvent::FileLoaded),
                ffi::MPV_EVENT_END_FILE => out.push(MpvEvent::EndFile),
                ffi::MPV_EVENT_PROPERTY_CHANGE => {
                    if !ev.data.is_null() {
                        let prop = unsafe { &*(ev.data as *const ffi::mpv_event_property) };
                        if let Some(parsed) = parse_property(ev.reply_userdata, prop) {
                            out.push(parsed);
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    pub fn load_file(&self, path: &Path, start_sec: Option<f64>) -> Result<(), EngineError> {
        let path_str = path.to_string_lossy();
        if let Some(sec) = start_sec {
            let start_val = format!("{sec:.2}");
            let _ = self.set_property_str("start", &start_val);
        } else {
            let _ = self.set_property_str("start", "none");
        }
        self.command(&["loadfile", &path_str, "replace"])?;
        self.set_paused(false)
    }

    pub fn add_subtitle(&self, path: &Path) -> Result<(), EngineError> {
        let path_str = path.to_string_lossy();
        self.command(&["sub-add", &path_str, "select"])
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), EngineError> {
        self.set_property_flag("pause", paused)
    }

    pub fn seek_absolute(&self, seconds: f64) -> Result<(), EngineError> {
        let s = format!("{seconds:.3}");
        self.command_async(&["seek", &s, "absolute+exact"])
    }

    pub fn seek_relative(&self, delta_sec: f64) -> Result<(), EngineError> {
        let s = format!("{delta_sec:.3}");
        self.command_async(&["seek", &s, "relative"])
    }

    pub fn step_frame(&self, forward: bool) -> Result<(), EngineError> {
        if forward {
            self.command_async(&["frame-step"])
        } else {
            self.command_async(&["frame-back-step"])
        }
    }

    pub fn set_speed(&self, speed: f64) -> Result<(), EngineError> {
        self.set_property_double("speed", speed)
    }

    pub fn set_audio(&self, volume: f32, muted: bool) -> Result<(), EngineError> {
        let _ = self.set_property_double("volume", volume as f64);
        self.set_property_flag("mute", muted)
    }

    pub fn set_ab_loop(&self, a: Option<f64>, b: Option<f64>) {
        match a {
            Some(v) => {
                let _ = self.set_property_double("ab-loop-a", v);
            }
            None => {
                let _ = self.set_property_str("ab-loop-a", "no");
            }
        }
        match b {
            Some(v) => {
                let _ = self.set_property_double("ab-loop-b", v);
            }
            None => {
                let _ = self.set_property_str("ab-loop-b", "no");
            }
        }
    }

    pub fn cycle_audio_track(&self) {
        let _ = self.command_async(&["cycle", "audio"]);
    }

    pub fn cycle_sub_track(&self) {
        let _ = self.command_async(&["cycle", "sub"]);
    }

    pub fn screenshot(&self) {
        let _ = self.command_async(&["screenshot", "video"]);
    }

    /// Must be called while the OpenGL context is still current before dropping!
    pub fn shutdown_gl(&mut self) {
        if !self.render_ctx.is_null() {
            unsafe {
                (self.api.render_context_set_update_callback)(
                    self.render_ctx,
                    None,
                    ptr::null_mut(),
                );
                (self.api.render_context_free)(self.render_ctx);
            }
            self.render_ctx = ptr::null_mut();
        }
        if !self.render_cb.is_null() {
            unsafe {
                drop(Box::from_raw(self.render_cb));
            }
            self.render_cb = ptr::null_mut();
        }
    }

    fn set_option_str(&self, key: &str, val: &str) -> Result<(), EngineError> {
        let k = CString::new(key).map_err(|_| EngineError::InvalidString)?;
        let v = CString::new(val).map_err(|_| EngineError::InvalidString)?;
        let rc = unsafe { (self.api.set_option_string)(self.handle, k.as_ptr(), v.as_ptr()) };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn observe(&self, id: u64, name: &str, format: c_int) -> Result<(), EngineError> {
        let cname = CString::new(name).map_err(|_| EngineError::InvalidString)?;
        let rc = unsafe { (self.api.observe_property)(self.handle, id, cname.as_ptr(), format) };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn command(&self, args: &[&str]) -> Result<(), EngineError> {
        let cargs: Vec<CString> = args
            .iter()
            .map(|&s| CString::new(s).map_err(|_| EngineError::InvalidString))
            .collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.api.command)(self.handle, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn command_async(&self, args: &[&str]) -> Result<(), EngineError> {
        let cargs: Vec<CString> = args
            .iter()
            .map(|&s| CString::new(s).map_err(|_| EngineError::InvalidString))
            .collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.api.command_async)(self.handle, 0, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn set_property_str(&self, key: &str, val: &str) -> Result<(), EngineError> {
        let k = CString::new(key).map_err(|_| EngineError::InvalidString)?;
        let v = CString::new(val).map_err(|_| EngineError::InvalidString)?;
        let rc = unsafe { (self.api.set_property_string)(self.handle, k.as_ptr(), v.as_ptr()) };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn set_property_flag(&self, key: &str, val: bool) -> Result<(), EngineError> {
        let k = CString::new(key).map_err(|_| EngineError::InvalidString)?;
        let mut flag: c_int = if val { 1 } else { 0 };
        let rc = unsafe {
            (self.api.set_property_async)(
                self.handle,
                0,
                k.as_ptr(),
                ffi::MPV_FORMAT_FLAG,
                (&mut flag as *mut c_int) as *mut c_void,
            )
        };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn set_property_double(&self, key: &str, val: f64) -> Result<(), EngineError> {
        let k = CString::new(key).map_err(|_| EngineError::InvalidString)?;
        let mut v = val;
        let rc = unsafe {
            (self.api.set_property_async)(
                self.handle,
                0,
                k.as_ptr(),
                ffi::MPV_FORMAT_DOUBLE,
                (&mut v as *mut f64) as *mut c_void,
            )
        };
        if rc < 0 {
            Err(self.err(rc))
        } else {
            Ok(())
        }
    }

    fn err(&self, code: c_int) -> EngineError {
        let msg = unsafe {
            let p = (self.api.error_string)(code);
            if p.is_null() {
                "unknown".to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        debug!("mpv error {code}: {msg}");
        EngineError::MpvError(code, msg)
    }
}

impl Drop for MpvInstance {
    fn drop(&mut self) {
        // Ensure render_ctx is freed before mpv_terminate_destroy.
        self.shutdown_gl();
        if !self.handle.is_null() {
            unsafe {
                (self.api.set_wakeup_callback)(self.handle, None, ptr::null_mut());
                (self.api.terminate_destroy)(self.handle);
            }
            self.handle = ptr::null_mut();
        }
        if !self.wakeup_cb.is_null() {
            unsafe {
                drop(Box::from_raw(self.wakeup_cb));
            }
            self.wakeup_cb = ptr::null_mut();
        }
    }
}

fn parse_property(userdata: u64, prop: &ffi::mpv_event_property) -> Option<MpvEvent> {
    if prop.data.is_null() {
        return None;
    }
    unsafe {
        match (userdata, prop.format) {
            (OBS_PAUSE, ffi::MPV_FORMAT_FLAG) => Some(MpvEvent::Paused(*(prop.data as *const c_int) != 0)),
            (OBS_TIME_POS, ffi::MPV_FORMAT_DOUBLE) => Some(MpvEvent::Position(*(prop.data as *const f64))),
            (OBS_DURATION, ffi::MPV_FORMAT_DOUBLE) => Some(MpvEvent::Duration(*(prop.data as *const f64))),
            (OBS_EOF, ffi::MPV_FORMAT_FLAG) => Some(MpvEvent::EofReached(*(prop.data as *const c_int) != 0)),
            (OBS_VID_W, ffi::MPV_FORMAT_INT64) => {
                let w = (*(prop.data as *const i64)).max(0) as u32;
                Some(MpvEvent::VideoWidth(w))
            }
            (OBS_VID_H, ffi::MPV_FORMAT_INT64) => {
                let h = (*(prop.data as *const i64)).max(0) as u32;
                Some(MpvEvent::VideoHeight(h))
            }
            (OBS_TITLE, ffi::MPV_FORMAT_STRING) => {
                let ptr = *(prop.data as *const *const c_char);
                if !ptr.is_null() {
                    Some(MpvEvent::MediaTitle(
                        CStr::from_ptr(ptr).to_string_lossy().into_owned(),
                    ))
                } else {
                    None
                }
            }
            (OBS_SPEED, ffi::MPV_FORMAT_DOUBLE) => Some(MpvEvent::Speed(*(prop.data as *const f64))),
            _ => None,
        }
    }
}
