//! Pure-native Android `NativeActivity` backend for MW3rust.
//!
//! - Dynamic EGL loader with OpenGL ES 3.0 context negotiation + ES 2.0 fallback.
//! - Monotonic frame pacing (`FramePacer`: 25/30/40/60 FPS) + swap interval hint.
//! - App-private storage (`internal_data_path`) for settings, HUD layout & saves.
//! - P0 `pointerId`-based multi-touch controller (`crate::input::MultiTouchInput`).
//! - Optional Android Gyroscope sensor (default OFF, safe fallback if missing).
//! - Real-time OpenSL ES 5-category procedural audio (`crate::audio_android`).
//!
//! Lifecycle design: NativeActivity callbacks never block on the game thread.
//! They publish state (window / input queue / lifecycle / resize) into `Shared`
//! and wake the game thread through a non-blocking pipe. The game thread owns
//! the EGL surface/context and renderer; it reconciles the published state in
//! order, so stale window or input pointers are never dereferenced after their
//! destroy callbacks return.

#![allow(
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::missing_safety_doc
)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::app::{Game, Screen};
use crate::audio_android::AudioPlayer;
use crate::input::{HudRects, MultiTouchInput};
use crate::pacing::FramePacer;
use crate::renderer::Renderer;
use crate::ui::{handle_menu_drag, handle_menu_tap};

// ---------------------------------------------------------------------------
// Android NDK constants
// ---------------------------------------------------------------------------
const LOOPER_ID_MAIN: c_int = 1;
const LOOPER_ID_INPUT: c_int = 2;
const ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: c_int = 1;
const ALOOPER_EVENT_INPUT: c_int = 1 << 0;

const AINPUT_EVENT_TYPE_KEY: c_int = 1;
const AINPUT_EVENT_TYPE_MOTION: c_int = 2;

const AKEY_EVENT_ACTION_DOWN: c_int = 0;
const AKEYCODE_BACK: c_int = 4;
const AKEYCODE_W: c_int = 51;
const AKEYCODE_A: c_int = 29;
const AKEYCODE_S: c_int = 47;
const AKEYCODE_D: c_int = 32;
const AKEYCODE_E: c_int = 33;
const AKEYCODE_SPACE: c_int = 62;
const AKEYCODE_C: c_int = 31;
const AKEYCODE_R: c_int = 46;
const AKEYCODE_G: c_int = 35;
const AKEYCODE_T: c_int = 48;
const AKEYCODE_Q: c_int = 45;
const AKEYCODE_SHIFT_LEFT: c_int = 59;
const AKEYCODE_ESCAPE: c_int = 111;

const AMOTION_EVENT_ACTION_MASK: c_int = 0xff;
const AMOTION_EVENT_ACTION_POINTER_INDEX_MASK: c_int = 0xff00;
const AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT: c_int = 8;
const AMOTION_EVENT_ACTION_DOWN: c_int = 0;
const AMOTION_EVENT_ACTION_UP: c_int = 1;
const AMOTION_EVENT_ACTION_MOVE: c_int = 2;
const AMOTION_EVENT_ACTION_CANCEL: c_int = 3;
const AMOTION_EVENT_ACTION_POINTER_DOWN: c_int = 5;
const AMOTION_EVENT_ACTION_POINTER_UP: c_int = 6;

const AWINDOW_FLAG_KEEP_SCREEN_ON: u32 = 0x0000_0080;
const AWINDOW_FLAG_FULLSCREEN: u32 = 0x0000_0400;

pub(crate) const ANDROID_LOG_INFO: c_int = 4;
pub(crate) const ANDROID_LOG_ERROR: c_int = 6;

const STATE_START: c_int = 1;
const STATE_RESUME: c_int = 2;
const STATE_PAUSE: c_int = 3;
const STATE_STOP: c_int = 4;

type EGLDisplay = *mut c_void;
type EGLConfig = *mut c_void;
type EGLContext = *mut c_void;
type EGLSurface = *mut c_void;
type EGLint = i32;
type EGLBoolean = u32;

const EGL_DEFAULT_DISPLAY: *mut c_void = ptr::null_mut();
const EGL_NO_DISPLAY: EGLDisplay = ptr::null_mut();
const EGL_NO_CONTEXT: EGLContext = ptr::null_mut();
const EGL_NO_SURFACE: EGLSurface = ptr::null_mut();
const EGL_RED_SIZE: EGLint = 0x3024;
const EGL_GREEN_SIZE: EGLint = 0x3023;
const EGL_BLUE_SIZE: EGLint = 0x3022;
const EGL_ALPHA_SIZE: EGLint = 0x3021;
const EGL_DEPTH_SIZE: EGLint = 0x3025;
const EGL_NATIVE_VISUAL_ID: EGLint = 0x302E;
const EGL_SURFACE_TYPE: EGLint = 0x3033;
const EGL_WINDOW_BIT: EGLint = 0x0004;
const EGL_RENDERABLE_TYPE: EGLint = 0x3040;
const EGL_OPENGL_ES2_BIT: EGLint = 0x0004;
const EGL_OPENGL_ES3_BIT: EGLint = 0x0040;
const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;
const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
const EGL_OPENGL_ES_API: EGLint = 0x30A0;
const EGL_NONE: EGLint = 0x3038;
const RTLD_LAZY: c_int = 1;

// Sensor constants (gyroscope optional, default OFF)
const ASENSOR_TYPE_GYROSCOPE: c_int = 4;

#[repr(C)]
pub struct ANativeActivity {
    pub callbacks: *mut ANativeActivityCallbacks,
    pub vm: *mut c_void,
    pub env: *mut c_void,
    pub clazz: *mut c_void,
    pub internal_data_path: *const c_char,
    pub external_data_path: *const c_char,
    pub sdk_version: i32,
    pub instance: *mut c_void,
    pub asset_manager: *mut c_void,
    pub obb_path: *const c_char,
}

#[repr(C)]
pub struct ANativeActivityCallbacks {
    pub on_start: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_resume: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_save_instance_state:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    pub on_pause: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_stop: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_destroy: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_window_focus_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    pub on_native_window_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    pub on_native_window_resized:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    pub on_native_window_redraw_needed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    pub on_native_window_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    pub on_input_queue_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    pub on_input_queue_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    pub on_content_rect_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, *const c_void)>,
    pub on_configuration_changed: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_low_memory: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
}

#[repr(C)]
pub struct ANativeWindow {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AInputQueue {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AInputEvent {
    _private: [u8; 0],
}
#[repr(C)]
pub struct ALooper {
    _private: [u8; 0],
}

#[link(name = "android")]
extern "C" {
    fn ALooper_prepare(opts: c_int) -> *mut ALooper;
    fn ALooper_pollOnce(
        timeout_millis: c_int,
        out_fd: *mut c_int,
        out_events: *mut c_int,
        out_data: *mut *mut c_void,
    ) -> c_int;
    fn ALooper_addFd(
        looper: *mut ALooper,
        fd: c_int,
        ident: c_int,
        events: c_int,
        callback: *const c_void,
        data: *mut c_void,
    ) -> c_int;
    fn ALooper_removeFd(looper: *mut ALooper, fd: c_int) -> c_int;
    fn AInputQueue_attachLooper(
        queue: *mut AInputQueue,
        looper: *mut ALooper,
        ident: c_int,
        callback: *const c_void,
        data: *mut c_void,
    );
    fn AInputQueue_detachLooper(queue: *mut AInputQueue);
    fn AInputQueue_getEvent(queue: *mut AInputQueue, out_event: *mut *mut AInputEvent) -> c_int;
    fn AInputQueue_preDispatchEvent(queue: *mut AInputQueue, event: *mut AInputEvent) -> c_int;
    fn AInputQueue_finishEvent(queue: *mut AInputQueue, event: *mut AInputEvent, handled: c_int);
    fn AInputEvent_getType(event: *const AInputEvent) -> c_int;
    fn AKeyEvent_getAction(event: *const AInputEvent) -> c_int;
    fn AKeyEvent_getKeyCode(event: *const AInputEvent) -> c_int;
    fn AMotionEvent_getAction(event: *const AInputEvent) -> c_int;
    fn AMotionEvent_getPointerCount(event: *const AInputEvent) -> usize;
    fn AMotionEvent_getPointerId(event: *const AInputEvent, pointer_index: usize) -> c_int;
    fn AMotionEvent_getX(event: *const AInputEvent, pointer_index: usize) -> f32;
    fn AMotionEvent_getY(event: *const AInputEvent, pointer_index: usize) -> f32;
    fn ANativeActivity_finish(activity: *mut ANativeActivity);
    fn ANativeActivity_setWindowFlags(
        activity: *mut ANativeActivity,
        add_flags: u32,
        remove_flags: u32,
    );
    fn ANativeWindow_setBuffersGeometry(
        window: *mut ANativeWindow,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    fn ANativeWindow_getWidth(window: *mut ANativeWindow) -> i32;
    fn ANativeWindow_getHeight(window: *mut ANativeWindow) -> i32;
    fn AAssetManager_open(mgr: *mut c_void, filename: *const c_char, mode: c_int) -> *mut c_void;
    fn AAsset_read(asset: *mut c_void, buf: *mut c_void, maxlen: usize) -> isize;
    fn AAsset_close(asset: *mut c_void);
    fn AAsset_getLength(asset: *mut c_void) -> isize;
}

const AASSET_MODE_BUFFER: c_int = 3;
static ASSET_MANAGER: std::sync::atomic::AtomicPtr<c_void> =
    std::sync::atomic::AtomicPtr::new(ptr::null_mut());

/// Publish the NativeActivity asset manager so the model/texture loader can
/// read bundled files from `assets/` inside the APK (not ordinary files).
pub(crate) fn set_asset_manager(mgr: *mut c_void) {
    ASSET_MANAGER.store(mgr, std::sync::atomic::Ordering::Release);
}

/// Read a file from the APK's `assets/` directory via `AAssetManager`.
/// `rel_path` is relative to `assets/` (e.g. `models/m4a1_fp.obj`).
pub fn read_apk_asset(rel_path: &str) -> Option<Vec<u8>> {
    let mgr = ASSET_MANAGER.load(std::sync::atomic::Ordering::Acquire);
    if mgr.is_null() {
        return None;
    }
    let c = CString::new(rel_path).ok()?;
    unsafe {
        let asset = AAssetManager_open(mgr, c.as_ptr(), AASSET_MODE_BUFFER);
        if asset.is_null() {
            return None;
        }
        let len = AAsset_getLength(asset).max(0) as usize;
        let mut buf = vec![0u8; len];
        let mut off = 0usize;
        while off < len {
            let n = AAsset_read(asset, buf[off..].as_mut_ptr() as *mut c_void, len - off);
            if n <= 0 {
                AAsset_close(asset);
                return None;
            }
            off += n as usize;
        }
        AAsset_close(asset);
        log_info(&format!("asset: loaded {} ({} bytes)", rel_path, len));
        Some(buf)
    }
}

extern "C" {
    fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2000000;

pub(crate) fn log_msg(prio: c_int, msg: &str) {
    use std::sync::OnceLock;
    type LogFn = unsafe extern "C" fn(c_int, *const c_char, *const c_char, ...) -> c_int;
    static LOG_FN: OnceLock<Option<LogFn>> = OnceLock::new();
    let f_opt = *LOG_FN.get_or_init(|| unsafe {
        let libname = CString::new("liblog.so").ok()?;
        let lib = dlopen(libname.as_ptr(), RTLD_LAZY);
        if lib.is_null() {
            return None;
        }
        let sym = CString::new("__android_log_print").ok()?;
        let p = dlsym(lib, sym.as_ptr());
        if p.is_null() {
            return None;
        }
        Some(std::mem::transmute_copy(&p))
    });
    if let Some(f) = f_opt {
        let clean: String = msg
            .chars()
            .map(|c| if c == '\0' { ' ' } else { c })
            .collect();
        if let (Ok(tag), Ok(text)) = (CString::new("MW3rust"), CString::new(clean)) {
            let fmt = b"%s\0".as_ptr() as *const c_char;
            unsafe {
                let _ = f(prio, tag.as_ptr(), fmt, text.as_ptr());
            }
        }
    }
}

fn log_error(msg: &str) {
    log_msg(ANDROID_LOG_ERROR, msg);
}

fn log_info(msg: &str) {
    log_msg(ANDROID_LOG_INFO, msg);
}

/// Optional diagnostic: current process resident memory from `/proc/self/status`.
#[cfg(feature = "dev_diagnostics")]
fn read_vm_rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Dynamic EGL loader (GLES 3.0 with graceful ES 2.0 fallback)
// ---------------------------------------------------------------------------
struct Egl {
    eglGetDisplay: unsafe extern "C" fn(*mut c_void) -> EGLDisplay,
    eglInitialize: unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> EGLBoolean,
    eglBindAPI: unsafe extern "C" fn(EGLint) -> EGLBoolean,
    eglGetError: unsafe extern "C" fn() -> EGLint,
    eglChooseConfig: unsafe extern "C" fn(
        EGLDisplay,
        *const EGLint,
        *mut EGLConfig,
        EGLint,
        *mut EGLint,
    ) -> EGLBoolean,
    eglGetConfigAttrib:
        unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLint, *mut EGLint) -> EGLBoolean,
    eglCreateWindowSurface:
        unsafe extern "C" fn(EGLDisplay, EGLConfig, *mut c_void, *const EGLint) -> EGLSurface,
    eglCreateContext:
        unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLContext, *const EGLint) -> EGLContext,
    eglMakeCurrent:
        unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLSurface, EGLContext) -> EGLBoolean,
    eglSwapBuffers: unsafe extern "C" fn(EGLDisplay, EGLSurface) -> EGLBoolean,
    eglSwapInterval: unsafe extern "C" fn(EGLDisplay, EGLint) -> EGLBoolean,
    eglQuerySurface:
        unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLint, *mut EGLint) -> EGLBoolean,
    eglDestroySurface: unsafe extern "C" fn(EGLDisplay, EGLSurface) -> EGLBoolean,
    eglDestroyContext: unsafe extern "C" fn(EGLDisplay, EGLContext) -> EGLBoolean,
    eglTerminate: unsafe extern "C" fn(EGLDisplay) -> EGLBoolean,
}

impl Egl {
    fn load() -> Option<Self> {
        unsafe {
            let name = CString::new("libEGL.so").ok()?;
            let lib = dlopen(name.as_ptr(), RTLD_LAZY);
            if lib.is_null() {
                log_error("Failed to dlopen libEGL.so");
                return None;
            }
            macro_rules! sym {
                ($s:ident) => {{
                    let c = CString::new(stringify!($s)).ok()?;
                    let p = dlsym(lib, c.as_ptr());
                    if p.is_null() {
                        log_error(&format!("Missing EGL symbol {}", stringify!($s)));
                        return None;
                    }
                    std::mem::transmute_copy(&p)
                }};
            }
            Some(Self {
                eglGetDisplay: sym!(eglGetDisplay),
                eglInitialize: sym!(eglInitialize),
                eglBindAPI: sym!(eglBindAPI),
                eglGetError: sym!(eglGetError),
                eglChooseConfig: sym!(eglChooseConfig),
                eglGetConfigAttrib: sym!(eglGetConfigAttrib),
                eglCreateWindowSurface: sym!(eglCreateWindowSurface),
                eglCreateContext: sym!(eglCreateContext),
                eglMakeCurrent: sym!(eglMakeCurrent),
                eglSwapBuffers: sym!(eglSwapBuffers),
                eglSwapInterval: sym!(eglSwapInterval),
                eglQuerySurface: sym!(eglQuerySurface),
                eglDestroySurface: sym!(eglDestroySurface),
                eglDestroyContext: sym!(eglDestroyContext),
                eglTerminate: sym!(eglTerminate),
            })
        }
    }
}

unsafe fn choose_config(egl: &Egl, display: EGLDisplay, attribs: &[EGLint]) -> Option<EGLConfig> {
    let mut cfg: EGLConfig = ptr::null_mut();
    let mut n: EGLint = 0;
    let ok = (egl.eglChooseConfig)(display, attribs.as_ptr(), &mut cfg, 1, &mut n);
    if ok != 0 && n >= 1 && !cfg.is_null() {
        Some(cfg)
    } else {
        None
    }
}

/// Sets buffer geometry for the candidate config and creates both the window
/// surface and the context. Returns `(surface, context, visual_format)`.
unsafe fn make_surface_and_context(
    egl: &Egl,
    display: EGLDisplay,
    config: EGLConfig,
    window: *mut ANativeWindow,
    scaled_w: i32,
    scaled_h: i32,
    version: EGLint,
) -> Option<(EGLSurface, EGLContext, EGLint)> {
    let mut format: EGLint = 0;
    let got_fmt = (egl.eglGetConfigAttrib)(display, config, EGL_NATIVE_VISUAL_ID, &mut format);
    let fmt = if got_fmt != 0 { format } else { 0 };
    let set_rc = ANativeWindow_setBuffersGeometry(window, scaled_w, scaled_h, fmt);
    if set_rc != 0 {
        log_error(&format!(
            "ANativeWindow_setBuffersGeometry({}x{}, fmt=0x{:x}) failed rc={}",
            scaled_w, scaled_h, fmt, set_rc
        ));
    }
    let surface = (egl.eglCreateWindowSurface)(display, config, window as *mut c_void, ptr::null());
    if surface == EGL_NO_SURFACE {
        return None;
    }
    let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE];
    let context = (egl.eglCreateContext)(display, config, EGL_NO_CONTEXT, ctx_attribs.as_ptr());
    if context == EGL_NO_CONTEXT {
        (egl.eglDestroySurface)(display, surface);
        return None;
    }
    Some((surface, context, fmt))
}

fn scaled_dims(native_w: i32, native_h: i32, res_scale: f32) -> (i32, i32) {
    let s = if res_scale.is_finite() {
        res_scale.clamp(0.5, 1.0)
    } else {
        1.0
    };
    let sw = ((native_w.max(1) as f32 * s).round() as i32).max(480);
    let sh = ((native_h.max(1) as f32 * s).round() as i32).max(270);
    (sw, sh)
}

struct EglState {
    egl: Egl,
    display: EGLDisplay,
    surface: EGLSurface,
    context: EGLContext,
    format: i32,
    window: *mut ANativeWindow,
    native_w: i32,
    native_h: i32,
    width: i32,
    height: i32,
    is_gles3: bool,
}

impl EglState {
    fn create(window: *mut ANativeWindow, res_scale: f32) -> Option<Self> {
        let egl = Egl::load()?;
        unsafe {
            let display = (egl.eglGetDisplay)(EGL_DEFAULT_DISPLAY);
            if display == EGL_NO_DISPLAY {
                log_error("eglGetDisplay returned EGL_NO_DISPLAY");
                return None;
            }
            let (mut maj, mut min) = (0, 0);
            if (egl.eglInitialize)(display, &mut maj, &mut min) == 0 {
                log_error(&format!(
                    "eglInitialize failed (eglGetError=0x{:x})",
                    (egl.eglGetError)()
                ));
                return None;
            }
            let _ = (egl.eglBindAPI)(EGL_OPENGL_ES_API);
            log_info(&format!("EGL {}.{} initialized", maj, min));

            let native_w = ANativeWindow_getWidth(window).max(1);
            let native_h = ANativeWindow_getHeight(window).max(1);
            let (scaled_w, scaled_h) = scaled_dims(native_w, native_h, res_scale);

            // Try ES 3.0 first, then gracefully fall back to a fresh ES 2.0 config.
            let attribs_es3 = [
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_ES3_BIT,
                EGL_SURFACE_TYPE,
                EGL_WINDOW_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_ALPHA_SIZE,
                8,
                EGL_DEPTH_SIZE,
                24,
                EGL_NONE,
            ];
            let attribs_es2 = [
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_ES2_BIT,
                EGL_SURFACE_TYPE,
                EGL_WINDOW_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_ALPHA_SIZE,
                8,
                EGL_DEPTH_SIZE,
                16,
                EGL_NONE,
            ];

            let mut surface = EGL_NO_SURFACE;
            let mut context = EGL_NO_CONTEXT;
            let mut format = 0;
            let mut is_gles3 = false;

            if let Some(cfg) = choose_config(&egl, display, &attribs_es3) {
                if let Some((s, c, f)) =
                    make_surface_and_context(&egl, display, cfg, window, scaled_w, scaled_h, 3)
                {
                    surface = s;
                    context = c;
                    format = f;
                    is_gles3 = true;
                } else {
                    log_error(&format!(
                        "ES3 surface/context creation failed (eglGetError=0x{:x}); trying ES2 fallback",
                        (egl.eglGetError)()
                    ));
                }
            }
            if context == EGL_NO_CONTEXT {
                match choose_config(&egl, display, &attribs_es2) {
                    Some(cfg) => {
                        if let Some((s, c, f)) = make_surface_and_context(
                            &egl, display, cfg, window, scaled_w, scaled_h, 2,
                        ) {
                            surface = s;
                            context = c;
                            format = f;
                            is_gles3 = false;
                        }
                    }
                    None => {
                        log_error("eglChooseConfig found no ES3 or ES2 window config");
                    }
                }
            }
            if surface == EGL_NO_SURFACE || context == EGL_NO_CONTEXT {
                log_error(&format!(
                    "EGL surface/context creation failed (eglGetError=0x{:x})",
                    (egl.eglGetError)()
                ));
                let _ = (egl.eglTerminate)(display);
                return None;
            }

            if (egl.eglMakeCurrent)(display, surface, surface, context) == 0 {
                log_error(&format!(
                    "eglMakeCurrent failed (eglGetError=0x{:x})",
                    (egl.eglGetError)()
                ));
                (egl.eglDestroyContext)(display, context);
                (egl.eglDestroySurface)(display, surface);
                let _ = (egl.eglTerminate)(display);
                return None;
            }
            let _ = (egl.eglSwapInterval)(display, 1);

            let (mut w, mut h) = (0, 0);
            (egl.eglQuerySurface)(display, surface, EGL_WIDTH, &mut w);
            (egl.eglQuerySurface)(display, surface, EGL_HEIGHT, &mut h);
            let width = if w > 0 { w } else { scaled_w };
            let height = if h > 0 { h } else { scaled_h };

            log_info(&format!(
                "Initialized {} context (surface {}x{}, window {}x{}, scale {:.2})",
                if is_gles3 {
                    "OpenGL ES 3.0"
                } else {
                    "OpenGL ES 2.0 fallback"
                },
                width,
                height,
                native_w,
                native_h,
                res_scale
            ));

            Some(Self {
                egl,
                display,
                surface,
                context,
                format,
                window,
                native_w,
                native_h,
                width,
                height,
                is_gles3,
            })
        }
    }

    fn apply_resolution_scale(&mut self, res_scale: f32) {
        let (sw, sh) = scaled_dims(self.native_w, self.native_h, res_scale);
        unsafe {
            let _ = ANativeWindow_setBuffersGeometry(self.window, sw, sh, self.format);
        }
        self.update_size();
    }

    fn on_window_resized(&mut self, res_scale: f32) {
        unsafe {
            self.native_w = ANativeWindow_getWidth(self.window).max(1);
            self.native_h = ANativeWindow_getHeight(self.window).max(1);
        }
        self.apply_resolution_scale(res_scale);
    }

    fn set_swap_interval(&self, interval: i32) {
        unsafe {
            let _ = (self.egl.eglSwapInterval)(self.display, interval);
        }
    }

    fn update_size(&mut self) {
        unsafe {
            let (mut w, mut h) = (0, 0);
            (self.egl.eglQuerySurface)(self.display, self.surface, EGL_WIDTH, &mut w);
            (self.egl.eglQuerySurface)(self.display, self.surface, EGL_HEIGHT, &mut h);
            if w > 0 && h > 0 {
                self.width = w;
                self.height = h;
            }
        }
    }

    fn swap(&self) {
        unsafe {
            let _ = (self.egl.eglSwapBuffers)(self.display, self.surface);
        }
    }
}

impl Drop for EglState {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.egl.eglMakeCurrent)(
                self.display,
                EGL_NO_SURFACE,
                EGL_NO_SURFACE,
                EGL_NO_CONTEXT,
            );
            if self.context != EGL_NO_CONTEXT {
                let _ = (self.egl.eglDestroyContext)(self.display, self.context);
            }
            if self.surface != EGL_NO_SURFACE {
                let _ = (self.egl.eglDestroySurface)(self.display, self.surface);
            }
            let _ = (self.egl.eglTerminate)(self.display);
        }
    }
}

/// Probe gyroscope sensor availability without failing if absent.
fn probe_gyroscope() -> bool {
    unsafe {
        let lib = dlopen(b"libandroid.so\0".as_ptr() as *const c_char, RTLD_LAZY);
        if lib.is_null() {
            return false;
        }
        let get_mgr = dlsym(
            lib,
            b"ASensorManager_getInstance\0".as_ptr() as *const c_char,
        );
        let get_def = dlsym(
            lib,
            b"ASensorManager_getDefaultSensor\0".as_ptr() as *const c_char,
        );
        if get_mgr.is_null() || get_def.is_null() {
            return false;
        }
        let f_mgr: unsafe extern "C" fn() -> *mut c_void = std::mem::transmute_copy(&get_mgr);
        let f_def: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void =
            std::mem::transmute_copy(&get_def);
        let mgr = f_mgr();
        if mgr.is_null() {
            return false;
        }
        !f_def(mgr, ASENSOR_TYPE_GYROSCOPE).is_null()
    }
}

// ---------------------------------------------------------------------------
// Activity <-> game thread command bridge
// ---------------------------------------------------------------------------
const CMD_WAKE: u8 = 1;

struct Shared {
    /// Latest native window published by the activity (null when destroyed).
    window: *mut ANativeWindow,
    /// Monotonically increments on every window create/destroy.
    window_gen: u64,
    /// Increments on window resize callbacks.
    window_resize_seq: u64,
    /// Latest AInputQueue published by the activity (null when destroyed).
    input: *mut AInputQueue,
    input_gen: u64,
    /// True when the game thread has attached `input` to its looper.
    input_attached: bool,
    state: c_int,
    destroy_requested: bool,
    exited: bool,
}

unsafe impl Send for Shared {}

struct Bridge {
    activity: *mut ANativeActivity,
    storage_dir: Option<PathBuf>,
    msg_read: c_int,
    msg_write: c_int,
    shared: Mutex<Shared>,
    cvar: Condvar,
}

unsafe impl Send for Bridge {}
unsafe impl Sync for Bridge {}

impl Drop for Bridge {
    fn drop(&mut self) {
        unsafe {
            if self.msg_read >= 0 {
                let _ = close(self.msg_read);
            }
            if self.msg_write >= 0 && self.msg_write != self.msg_read {
                let _ = close(self.msg_write);
            }
        }
    }
}

fn lock_shared(b: &Bridge) -> MutexGuard<'_, Shared> {
    b.shared.lock().unwrap_or_else(|e| e.into_inner())
}

impl Bridge {
    /// Non-blocking wakeup write. Command contents do not matter; the game
    /// thread re-reads the latest published state after every wakeup, so lost
    /// bytes on a full pipe can never lose a state transition.
    fn send_cmd(&self, cmd: u8) {
        unsafe {
            let _ = write(self.msg_write, &cmd as *const u8 as *const c_void, 1);
        }
    }
}

fn drain_pipe(fd: c_int) {
    unsafe {
        let mut buf = [0u8; 64];
        while read(fd, buf.as_mut_ptr() as *mut c_void, buf.len()) > 0 {}
    }
}

fn run_game_loop(bridge: Arc<Bridge>) {
    unsafe {
        let looper = ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
        if looper.is_null() {
            log_error("ALooper_prepare failed for game thread");
            let mut s = lock_shared(&bridge);
            s.exited = true;
            drop(s);
            bridge.cvar.notify_all();
            return;
        }
        let add_rc = ALooper_addFd(
            looper,
            bridge.msg_read,
            LOOPER_ID_MAIN,
            ALOOPER_EVENT_INPUT,
            ptr::null(),
            ptr::null_mut(),
        );
        if add_rc < 0 {
            log_error("ALooper_addFd failed for command pipe");
        }

        let mut cur_queue: *mut AInputQueue = ptr::null_mut();
        let mut egl: Option<EglState> = None;
        let mut egl_gen: u64 = 0;
        let mut egl_failed_gen: u64 = 0;
        let mut egl_retry_at: Option<Instant> = None;
        let mut renderer: Option<Renderer> = None;
        let mut renderer_retry_at: Option<Instant> = None;
        let mut applied_use_mipmaps = false;
        let mut applied_res_scale: f32 = 0.0;
        let mut applied_resize_seq: u64 = 0;
        let mut applied_state: c_int = 0;

        let audio = AudioPlayer::new();
        if audio.is_none() {
            log_info("OpenSL ES audio unavailable; continuing without sound");
        }
        let mut game = Game::new();
        if let Some(ref dir) = bridge.storage_dir {
            game.init_storage(dir.clone());
        }
        game.gyro_available = probe_gyroscope();
        if let Some(ref a) = audio {
            a.set_settings(game.settings.audio);
        }

        let mut touch = MultiTouchInput::new();
        let mut pacer = FramePacer::new(game.settings.fps_limit);
        let mut app_active = true;
        let mut last_tick = Instant::now();
        #[cfg(feature = "dev_diagnostics")]
        let mut last_diag_log = 0.0f32;

        log_info(&format!(
            "MW3rust v{} game thread started (gyro_available={})",
            env!("CARGO_PKG_VERSION"),
            game.gyro_available
        ));

        loop {
            let timeout_ms = if egl.is_some() && app_active { 1 } else { 50 };
            let (mut fd, mut events, mut data) = (0, 0, ptr::null_mut());
            let ident = ALooper_pollOnce(timeout_ms, &mut fd, &mut events, &mut data);
            if ident == LOOPER_ID_MAIN {
                drain_pipe(bridge.msg_read);
            }

            let (st, win, win_gen, resize_seq, destroy_req) = {
                let s = lock_shared(&bridge);
                (
                    s.state,
                    s.window,
                    s.window_gen,
                    s.window_resize_seq,
                    s.destroy_requested,
                )
            };

            if destroy_req {
                log_info("Game thread received destroy request; shutting down");
                break;
            }

            // ----- Lifecycle state transitions -----
            if st != applied_state {
                let was_active = applied_state == 0
                    || applied_state == STATE_START
                    || applied_state == STATE_RESUME;
                let is_active = st == STATE_START || st == STATE_RESUME;
                applied_state = st;
                if was_active && !is_active {
                    touch.cancel_all();
                    game.save_settings();
                    game.save_hud();
                    if let Some(ref a) = audio {
                        a.pause(true);
                    }
                    if game.screen == Screen::Playing {
                        game.screen = Screen::Paused;
                    }
                    log_info("App paused/stopped; state saved");
                } else if !was_active && is_active {
                    pacer.reset_clock();
                    last_tick = Instant::now();
                    if let Some(ref a) = audio {
                        a.pause(false);
                    }
                    log_info("App resumed");
                }
                app_active = is_active;
            }

            // ----- Window / EGL reconciliation -----
            if egl.is_some() && (win.is_null() || win_gen != egl_gen) {
                // Drop the renderer before releasing its context, and release
                // the old context BEFORE creating the replacement below.
                renderer = None;
                egl = None;
                egl_gen = 0;
                egl_retry_at = None;
                renderer_retry_at = None;
                log_info("EGL surface released (window destroyed/changed)");
            }

            if win.is_null() {
                egl_retry_at = None;
            }
            if egl.is_none() && !win.is_null() {
                let now = Instant::now();
                let new_window = win_gen != egl_failed_gen;
                if new_window || egl_retry_at.map_or(true, |t| now >= t) {
                    let scale = game.settings.graphics.params().resolution_scale;
                    match EglState::create(win, scale) {
                        Some(e) => {
                            egl_gen = win_gen;
                            applied_res_scale = scale;
                            egl_retry_at = None;
                            renderer_retry_at = None;
                            applied_use_mipmaps = game.settings.graphics.params().use_mipmaps;
                            game.gl_version_label =
                                if e.is_gles3 { "GLES 3.0" } else { "GLES 2.0" };
                            e.set_swap_interval(game.settings.fps_limit.swap_interval());
                            log_info("EGL window surface ready");
                            egl = Some(e);
                            pacer.reset_clock();
                            last_tick = Instant::now();
                        }
                        None => {
                            egl_failed_gen = win_gen;
                            egl_retry_at = Some(now + Duration::from_millis(500));
                            log_error("EGL/window initialization failed; retrying in 500ms");
                        }
                    }
                }
            }

            if resize_seq != applied_resize_seq {
                applied_resize_seq = resize_seq;
                if let Some(ref mut e) = egl {
                    let scale = game.settings.graphics.params().resolution_scale;
                    e.on_window_resized(scale);
                    applied_res_scale = scale;
                    log_info(&format!(
                        "Window resized; EGL surface is now {}x{}",
                        e.width, e.height
                    ));
                }
            }

            // ----- Renderer reconciliation (with visible fallback) -----
            if egl.is_some() && renderer.is_none() {
                let now = Instant::now();
                if renderer_retry_at.map_or(true, |t| now >= t) {
                    let use_mip = game.settings.graphics.params().use_mipmaps;
                    match Renderer::new(&game.map, use_mip) {
                        Some(r) => {
                            renderer = Some(r);
                            applied_use_mipmaps = use_mip;
                            renderer_retry_at = None;
                            pacer.reset_clock();
                            log_info("Renderer initialized; rendering campaign");
                        }
                        None => {
                            renderer_retry_at = Some(now + Duration::from_millis(500));
                            log_error("Renderer initialization failed; will retry in 500ms");
                        }
                    }
                }
            }

            // ----- Settings changes (resolution scale / mipmaps / audio) -----
            if game.settings_dirty {
                game.settings_dirty = false;
                pacer.set_limit(game.settings.fps_limit);
                if let Some(ref a) = audio {
                    a.set_settings(game.settings.audio);
                }
                let params = game.settings.graphics.params();
                if (params.resolution_scale - applied_res_scale).abs() > 0.02 {
                    if let Some(ref mut e) = egl {
                        e.apply_resolution_scale(params.resolution_scale);
                    }
                    applied_res_scale = params.resolution_scale;
                }
                if renderer.is_some() && params.use_mipmaps != applied_use_mipmaps {
                    renderer = None;
                    renderer_retry_at = None;
                    log_info("Graphics preset changed; rebuilding renderer");
                }
                if let Some(ref e) = egl {
                    e.set_swap_interval(game.settings.fps_limit.swap_interval());
                }
            }

            // ----- Input queue attach + event drain (serialized with destroy) -----
            let (render_w, render_h, native_w, native_h) = match egl.as_ref() {
                Some(e) => (
                    e.width as f32,
                    e.height as f32,
                    e.native_w.max(1) as f32,
                    e.native_h.max(1) as f32,
                ),
                None => (1280.0, 720.0, 1280.0, 720.0),
            };
            {
                let mut s = lock_shared(&bridge);
                if cur_queue != s.input {
                    cur_queue = ptr::null_mut();
                    if !s.input.is_null() {
                        if !s.input_attached {
                            AInputQueue_attachLooper(
                                s.input,
                                looper,
                                LOOPER_ID_INPUT,
                                ptr::null(),
                                ptr::null_mut(),
                            );
                            s.input_attached = true;
                            log_info("Input queue attached");
                        }
                        cur_queue = s.input;
                    } else if s.input_attached {
                        s.input_attached = false;
                    }
                }
                if !cur_queue.is_null() {
                    let mut event: *mut AInputEvent = ptr::null_mut();
                    while AInputQueue_getEvent(cur_queue, &mut event) >= 0 {
                        if event.is_null() {
                            break;
                        }
                        if AInputQueue_preDispatchEvent(cur_queue, event) != 0 {
                            continue;
                        }
                        let handled = handle_input_event(
                            event,
                            render_w,
                            render_h,
                            native_w,
                            native_h,
                            &mut touch,
                            &mut game,
                            bridge.activity,
                        );
                        AInputQueue_finishEvent(cur_queue, event, handled as c_int);
                    }
                }
            }

            if game.exit_requested {
                game.exit_requested = false;
                log_info("Exit requested; finishing activity");
                ANativeActivity_finish(bridge.activity);
            }

            // ----- Simulate + render -----
            if app_active {
                if let Some(ref mut e) = egl {
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f32().clamp(0.0, 0.05);
                    last_tick = now;

                    let inp = touch.drain_frame(
                        game.settings.ads_mode,
                        game.settings.peek_enabled,
                        game.settings.peek_mode,
                        game.settings.auto_ads_on_peek,
                    );
                    game.joy_active = touch.is_joystick_active();
                    game.joy_knob = touch.joy_axis();
                    game.step(dt, &inp);
                    game.measured_fps = pacer.measured_fps();
                    #[cfg(feature = "dev_diagnostics")]
                    {
                        game.diag_mem_kb = read_vm_rss_kb();
                        if game.real_time - last_diag_log >= 5.0 {
                            last_diag_log = game.real_time;
                            log_info(&format!(
                                "DIAG fps={:.1} frame_ms={:.2} rss_kb={} gl={}",
                                game.measured_fps,
                                game.diag_frame_ms,
                                game.diag_mem_kb,
                                game.gl_version_label
                            ));
                        }
                    }

                    if let Some(ref a) = audio {
                        a.set_ambient_enabled(game.screen == Screen::Playing);
                        for s in game.take_sounds() {
                            a.play(s);
                        }
                    } else {
                        game.pending_sounds.clear();
                    }

                    e.update_size();
                    if let Some(ref mut r) = renderer {
                        r.render(&game, e.width, e.height);
                    } else {
                        crate::renderer::render_fallback_clear();
                    }
                    e.swap();
                    pacer.end_frame();
                } else {
                    last_tick = Instant::now();
                    std::thread::sleep(Duration::from_millis(8));
                }
            } else {
                last_tick = Instant::now();
            }
        }

        // ----- Cleanup -----
        game.save_settings();
        game.save_hud();
        if let Some(ref a) = audio {
            a.pause(true);
        }
        drop(renderer);
        {
            let mut s = lock_shared(&bridge);
            if !cur_queue.is_null() && s.input_attached && s.input == cur_queue {
                AInputQueue_detachLooper(cur_queue);
                s.input_attached = false;
            }
            s.input = ptr::null_mut();
            s.input_gen = s.input_gen.wrapping_add(1);
            s.window = ptr::null_mut();
            s.window_gen = s.window_gen.wrapping_add(1);
        }
        drop(egl);
        drop(audio);
        let _ = ALooper_removeFd(looper, bridge.msg_read);
        {
            let mut s = lock_shared(&bridge);
            s.exited = true;
        }
        bridge.cvar.notify_all();
        log_info("Game thread exited cleanly");
    }
}

unsafe fn handle_input_event(
    event: *const AInputEvent,
    w: f32,
    h: f32,
    native_w: f32,
    native_h: f32,
    touch: &mut MultiTouchInput,
    game: &mut Game,
    activity: *mut ANativeActivity,
) -> bool {
    // Input events arrive in native window pixels while the render surface
    // (and therefore HUD layout) uses the scaled resolution buffer.
    let sx = if native_w > 0.0 { w / native_w } else { 1.0 };
    let sy = if native_h > 0.0 { h / native_h } else { 1.0 };

    match AInputEvent_getType(event) {
        AINPUT_EVENT_TYPE_MOTION => {
            let action_raw = AMotionEvent_getAction(event);
            let action = action_raw & AMOTION_EVENT_ACTION_MASK;
            let count = AMotionEvent_getPointerCount(event);
            let rects = HudRects::compute(w, h, &game.hud_cfg);
            let sens = game.active_look_sensitivity(game.ads_blend > 0.35);

            match action {
                AMOTION_EVENT_ACTION_DOWN | AMOTION_EVENT_ACTION_POINTER_DOWN => {
                    let idx = ((action_raw & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK)
                        >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT)
                        as usize;
                    if idx < count {
                        let id = AMotionEvent_getPointerId(event, idx);
                        let x = AMotionEvent_getX(event, idx) * sx;
                        let y = AMotionEvent_getY(event, idx) * sy;
                        if game.screen == Screen::Playing {
                            let interact_vis =
                                game.mission.context_prompt(game.player_pos).is_some();
                            touch.pointer_down(
                                id,
                                x,
                                y,
                                &rects,
                                game.settings.ads_mode,
                                game.settings.peek_enabled,
                                game.settings.peek_mode,
                                interact_vis,
                            );
                        } else {
                            handle_menu_tap(game, x, y, w, h);
                        }
                    }
                }
                AMOTION_EVENT_ACTION_MOVE => {
                    for i in 0..count {
                        let id = AMotionEvent_getPointerId(event, i);
                        let x = AMotionEvent_getX(event, i) * sx;
                        let y = AMotionEvent_getY(event, i) * sy;
                        if game.screen == Screen::Playing {
                            touch.pointer_move(id, x, y, &rects, sens);
                        } else {
                            handle_menu_drag(game, x, y, w, h);
                        }
                    }
                }
                AMOTION_EVENT_ACTION_UP | AMOTION_EVENT_ACTION_POINTER_UP => {
                    let idx = ((action_raw & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK)
                        >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT)
                        as usize;
                    if idx < count {
                        let id = AMotionEvent_getPointerId(event, idx);
                        touch.pointer_up(id);
                    }
                }
                AMOTION_EVENT_ACTION_CANCEL => {
                    touch.cancel_all();
                }
                _ => {}
            }
            true
        }
        AINPUT_EVENT_TYPE_KEY => {
            let act = AKeyEvent_getAction(event);
            let code = AKeyEvent_getKeyCode(event);
            let down = act == AKEY_EVENT_ACTION_DOWN;
            match code {
                AKEYCODE_BACK | AKEYCODE_ESCAPE if down => {
                    touch.cancel_all();
                    match game.screen {
                        Screen::Playing => game.screen = Screen::Paused,
                        Screen::Paused => game.screen = Screen::Playing,
                        Screen::Settings | Screen::HudEditor => game.close_subscreen(),
                        Screen::MissionSelect
                        | Screen::Loadout
                        | Screen::Credits
                        | Screen::GameOver
                        | Screen::MissionComplete => game.screen = Screen::Start,
                        Screen::Start => {
                            log_info("Back pressed on start screen; finishing activity");
                            ANativeActivity_finish(activity);
                        }
                    }
                    true
                }
                AKEYCODE_W => {
                    touch.k_w = down;
                    true
                }
                AKEYCODE_A => {
                    touch.k_a = down;
                    true
                }
                AKEYCODE_S => {
                    touch.k_s = down;
                    true
                }
                AKEYCODE_D => {
                    touch.k_d = down;
                    true
                }
                AKEYCODE_SHIFT_LEFT => {
                    touch.k_sprint = down;
                    true
                }
                AKEYCODE_SPACE if down => {
                    touch.queue_jump();
                    true
                }
                AKEYCODE_C if down => {
                    touch.queue_crouch();
                    true
                }
                AKEYCODE_R if down => {
                    touch.queue_reload();
                    true
                }
                AKEYCODE_Q if down => {
                    touch.queue_switch();
                    true
                }
                AKEYCODE_G if down => {
                    touch.queue_frag();
                    true
                }
                AKEYCODE_T if down => {
                    touch.queue_tactical();
                    true
                }
                AKEYCODE_E if down => {
                    touch.queue_interact();
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

unsafe fn bridge_from<'a>(activity: *mut ANativeActivity) -> &'a Bridge {
    &*((*activity).instance as *const Bridge)
}

unsafe extern "C" fn on_start(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    lock_shared(b).state = STATE_START;
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_resume(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    lock_shared(b).state = STATE_RESUME;
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_pause(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    lock_shared(b).state = STATE_PAUSE;
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_stop(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    lock_shared(b).state = STATE_STOP;
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_window_created(activity: *mut ANativeActivity, window: *mut ANativeWindow) {
    let b = bridge_from(activity);
    {
        let mut s = lock_shared(b);
        s.window = window;
        s.window_gen = s.window_gen.wrapping_add(1);
    }
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_window_resized(
    activity: *mut ANativeActivity,
    _window: *mut ANativeWindow,
) {
    let b = bridge_from(activity);
    {
        let mut s = lock_shared(b);
        s.window_resize_seq = s.window_resize_seq.wrapping_add(1);
    }
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_window_redraw_needed(
    activity: *mut ANativeActivity,
    _window: *mut ANativeWindow,
) {
    let b = bridge_from(activity);
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_window_destroyed(
    activity: *mut ANativeActivity,
    _window: *mut ANativeWindow,
) {
    let b = bridge_from(activity);
    {
        let mut s = lock_shared(b);
        s.window = ptr::null_mut();
        s.window_gen = s.window_gen.wrapping_add(1);
    }
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_input_created(activity: *mut ANativeActivity, queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    {
        let mut s = lock_shared(b);
        if s.input_attached && !s.input.is_null() && s.input != queue {
            AInputQueue_detachLooper(s.input);
            s.input_attached = false;
        }
        s.input = queue;
        s.input_gen = s.input_gen.wrapping_add(1);
    }
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_input_destroyed(activity: *mut ANativeActivity, queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    {
        let mut s = lock_shared(b);
        // Ignore stale destroy callbacks for an older queue if a newer queue
        // was already published.
        if s.input == queue {
            if s.input_attached && !s.input.is_null() {
                AInputQueue_detachLooper(s.input);
                s.input_attached = false;
            }
            s.input = ptr::null_mut();
            s.input_gen = s.input_gen.wrapping_add(1);
        }
    }
    b.send_cmd(CMD_WAKE);
}
unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
    let raw = (*activity).instance as *const Bridge;
    (*activity).instance = ptr::null_mut();
    if raw.is_null() {
        return;
    }
    // Reclaim the Arc clone that was stored in `activity.instance`.
    let b = Arc::from_raw(raw);
    log_info("NativeActivity onDestroy: signaling game thread");
    {
        let mut s = lock_shared(&b);
        s.destroy_requested = true;
    }
    b.send_cmd(CMD_WAKE);
    // Give the game thread a short, bounded window to save/clean up. Never
    // block indefinitely in an Activity lifecycle callback.
    let deadline = Instant::now() + Duration::from_millis(200);
    let mut s = lock_shared(&b);
    while !s.exited {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let (guard, timeout) = b
            .cvar
            .wait_timeout(s, deadline - now)
            .unwrap_or_else(|e| e.into_inner());
        s = guard;
        if timeout.timed_out() && !s.exited {
            break;
        }
    }
    drop(s);
    // `b` is dropped here; if the game thread already exited this releases the
    // final Arc and closes the pipe fds. Otherwise the thread owns the last
    // reference and closes them on exit.
}

#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut ANativeActivity,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    {
        static HOOK_ONCE: std::sync::Once = std::sync::Once::new();
        HOOK_ONCE.call_once(|| {
            let prev_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log_error(&format!("RUST PANIC: {}", info));
                prev_hook(info);
            }));
        });
    }

    log_info(&format!(
        "ANativeActivity_onCreate v{}",
        env!("CARGO_PKG_VERSION")
    ));
    if activity.is_null() {
        return;
    }
    if (*activity).callbacks.is_null() {
        log_error("ANativeActivity callbacks pointer is null");
        return;
    }
    set_asset_manager((*activity).asset_manager);
    ANativeActivity_setWindowFlags(
        activity,
        AWINDOW_FLAG_KEEP_SCREEN_ON | AWINDOW_FLAG_FULLSCREEN,
        0,
    );

    let storage_dir = if !(*activity).internal_data_path.is_null() {
        CStr::from_ptr((*activity).internal_data_path)
            .to_str()
            .ok()
            .map(PathBuf::from)
    } else {
        None
    };

    let mut fds = [0 as c_int; 2];
    if pipe2(fds.as_mut_ptr(), O_NONBLOCK | O_CLOEXEC) != 0 {
        log_error("pipe2 failed; cannot start game bridge");
        return;
    }

    let bridge = Arc::new(Bridge {
        activity,
        storage_dir,
        msg_read: fds[0],
        msg_write: fds[1],
        shared: Mutex::new(Shared {
            window: ptr::null_mut(),
            window_gen: 0,
            window_resize_seq: 0,
            input: ptr::null_mut(),
            input_gen: 0,
            input_attached: false,
            state: STATE_START,
            destroy_requested: false,
            exited: false,
        }),
        cvar: Condvar::new(),
    });

    let cb = &mut *(*activity).callbacks;
    cb.on_start = Some(on_start);
    cb.on_resume = Some(on_resume);
    cb.on_pause = Some(on_pause);
    cb.on_stop = Some(on_stop);
    cb.on_destroy = Some(on_destroy);
    cb.on_native_window_created = Some(on_window_created);
    cb.on_native_window_resized = Some(on_window_resized);
    cb.on_native_window_redraw_needed = Some(on_window_redraw_needed);
    cb.on_native_window_destroyed = Some(on_window_destroyed);
    cb.on_input_queue_created = Some(on_input_created);
    cb.on_input_queue_destroyed = Some(on_input_destroyed);

    let thread_bridge = Arc::clone(&bridge);
    match std::thread::Builder::new()
        .name("mw3rust-game".into())
        .spawn(move || run_game_loop(thread_bridge))
    {
        Ok(_) => {
            let raw = Arc::into_raw(bridge);
            (*activity).instance = raw as *mut c_void;
            log_info("Game thread spawned");
        }
        Err(e) => {
            log_error(&format!("Failed to spawn game thread: {}", e));
            (*activity).instance = ptr::null_mut();
        }
    }
}
