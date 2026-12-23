//! Pure-native Android `NativeActivity` backend for MW3rust v2.0.0.
//!
//! - Dynamic EGL loader with OpenGL ES 3.0 context negotiation + ES 2.0 fallback.
//! - Monotonic frame pacing (`FramePacer`: 25/30/40/60 FPS) + swap interval hint.
//! - App-private storage (`internal_data_path`) for settings, HUD layout & saves.
//! - P0 `pointerId`-based multi-touch controller (`crate::input::MultiTouchInput`).
//! - Optional Android Gyroscope sensor (default OFF, safe fallback if missing).
//! - Real-time OpenSL ES 5-category procedural audio (`crate::audio_android`).

#![allow(non_camel_case_types, non_snake_case, dead_code, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::app::{Game, Screen};
use crate::input::{HudRects, MultiTouchInput};
use crate::pacing::FramePacer;
use crate::renderer::Renderer;
use crate::audio_android::AudioPlayer;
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

const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_ERROR: c_int = 6;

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

fn log_msg(prio: c_int, msg: &str) {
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
        if let (Ok(tag), Ok(text)) = (CString::new("MW3rust"), CString::new(msg)) {
            let fmt = b"%s\0".as_ptr() as *const c_char;
            unsafe {
                let _ = f(prio, tag.as_ptr(), fmt, text.as_ptr());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dynamic EGL loader (GLES 3.0 with graceful ES 2.0 fallback)
// ---------------------------------------------------------------------------
struct Egl {
    eglGetDisplay: unsafe extern "C" fn(*mut c_void) -> EGLDisplay,
    eglInitialize: unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> EGLBoolean,
    eglChooseConfig: unsafe extern "C" fn(EGLDisplay, *const EGLint, *mut EGLConfig, EGLint, *mut EGLint) -> EGLBoolean,
    eglGetConfigAttrib: unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLint, *mut EGLint) -> EGLBoolean,
    eglCreateWindowSurface: unsafe extern "C" fn(EGLDisplay, EGLConfig, *mut c_void, *const EGLint) -> EGLSurface,
    eglCreateContext: unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLContext, *const EGLint) -> EGLContext,
    eglMakeCurrent: unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLSurface, EGLContext) -> EGLBoolean,
    eglSwapBuffers: unsafe extern "C" fn(EGLDisplay, EGLSurface) -> EGLBoolean,
    eglSwapInterval: unsafe extern "C" fn(EGLDisplay, EGLint) -> EGLBoolean,
    eglQuerySurface: unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLint, *mut EGLint) -> EGLBoolean,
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
                return None;
            }
            macro_rules! sym {
                ($s:ident) => {{
                    let c = CString::new(stringify!($s)).ok()?;
                    let p = dlsym(lib, c.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute_copy(&p)
                }};
            }
            Some(Self {
                eglGetDisplay: sym!(eglGetDisplay),
                eglInitialize: sym!(eglInitialize),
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
                return None;
            }
            let (mut maj, mut min) = (0, 0);
            if (egl.eglInitialize)(display, &mut maj, &mut min) == 0 {
                return None;
            }

            // Try ES 3.0 config first, gracefully fall back to ES 2.0
            let attribs_es3 = [
                EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
                EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
                EGL_DEPTH_SIZE, 24,
                EGL_NONE,
            ];
            let attribs_es2 = [
                EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
                EGL_DEPTH_SIZE, 16,
                EGL_NONE,
            ];

            let mut config: EGLConfig = ptr::null_mut();
            let mut num_configs = 0;
            let mut try_es3 = (egl.eglChooseConfig)(display, attribs_es3.as_ptr(), &mut config, 1, &mut num_configs) != 0 && num_configs >= 1;
            if !try_es3 {
                if (egl.eglChooseConfig)(display, attribs_es2.as_ptr(), &mut config, 1, &mut num_configs) == 0 || num_configs < 1 {
                    return None;
                }
            }

            let mut format = 0;
            (egl.eglGetConfigAttrib)(display, config, EGL_NATIVE_VISUAL_ID, &mut format);
            let native_w = ANativeWindow_getWidth(window).max(640);
            let native_h = ANativeWindow_getHeight(window).max(360);
            let scaled_w = ((native_w as f32 * res_scale).round() as i32).max(480);
            let scaled_h = ((native_h as f32 * res_scale).round() as i32).max(270);
            let _ = ANativeWindow_setBuffersGeometry(window, scaled_w, scaled_h, format);

            let surface = (egl.eglCreateWindowSurface)(display, config, window as *mut c_void, ptr::null());
            if surface == EGL_NO_SURFACE {
                return None;
            }

            let mut context = EGL_NO_CONTEXT;
            let mut is_gles3 = false;
            if try_es3 {
                let ctx_es3 = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                context = (egl.eglCreateContext)(display, config, EGL_NO_CONTEXT, ctx_es3.as_ptr());
                if context != EGL_NO_CONTEXT {
                    is_gles3 = true;
                } else {
                    try_es3 = false;
                }
            }
            if !try_es3 {
                let ctx_es2 = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
                context = (egl.eglCreateContext)(display, config, EGL_NO_CONTEXT, ctx_es2.as_ptr());
            }
            if context == EGL_NO_CONTEXT {
                (egl.eglDestroySurface)(display, surface);
                return None;
            }
            if (egl.eglMakeCurrent)(display, surface, surface, context) == 0 {
                (egl.eglDestroyContext)(display, context);
                (egl.eglDestroySurface)(display, surface);
                return None;
            }
            let _ = (egl.eglSwapInterval)(display, 1);

            let (mut w, mut h) = (0, 0);
            (egl.eglQuerySurface)(display, surface, EGL_WIDTH, &mut w);
            (egl.eglQuerySurface)(display, surface, EGL_HEIGHT, &mut h);
            log_msg(ANDROID_LOG_INFO, if is_gles3 { "Initialized OpenGL ES 3.0 context" } else { "Initialized OpenGL ES 2.0 fallback context" });

            Some(Self {
                egl,
                display,
                surface,
                context,
                format,
                window,
                native_w,
                native_h,
                width: w.max(1),
                height: h.max(1),
                is_gles3,
            })
        }
    }

    fn apply_resolution_scale(&mut self, res_scale: f32) {
        let sw = ((self.native_w as f32 * res_scale).round() as i32).max(480);
        let sh = ((self.native_h as f32 * res_scale).round() as i32).max(270);
        unsafe {
            let _ = ANativeWindow_setBuffersGeometry(self.window, sw, sh, self.format);
        }
        self.update_size();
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
            let _ = (self.egl.eglMakeCurrent)(self.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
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
        let get_mgr = dlsym(lib, b"ASensorManager_getInstance\0".as_ptr() as *const c_char);
        let get_def = dlsym(lib, b"ASensorManager_getDefaultSensor\0".as_ptr() as *const c_char);
        if get_mgr.is_null() || get_def.is_null() {
            return false;
        }
        let f_mgr: unsafe extern "C" fn() -> *mut c_void = std::mem::transmute_copy(&get_mgr);
        let f_def: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void = std::mem::transmute_copy(&get_def);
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
const CMD_WINDOW_CREATED: u8 = 1;
const CMD_WINDOW_DESTROYED: u8 = 2;
const CMD_INPUT_CREATED: u8 = 3;
const CMD_INPUT_DESTROYED: u8 = 4;
const CMD_STATE: u8 = 5;
const CMD_DESTROY: u8 = 6;

struct Shared {
    pending_window: *mut ANativeWindow,
    pending_input: *mut AInputQueue,
    state: c_int,
    destroy_requested: bool,
    window_ack: bool,
    input_ack: bool,
    destroyed_ack: bool,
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

impl Bridge {
    fn send_cmd(&self, cmd: u8) {
        unsafe {
            let _ = write(self.msg_write, &cmd as *const u8 as *const c_void, 1);
        }
    }
}

fn run_game_loop(bridge: Arc<Bridge>) {
    unsafe {
        let looper = ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
        let _ = ALooper_addFd(looper, bridge.msg_read, LOOPER_ID_MAIN, ALOOPER_EVENT_INPUT, ptr::null(), ptr::null_mut());

        let mut cur_queue: *mut AInputQueue = ptr::null_mut();
        let mut egl: Option<EglState> = None;
        let mut renderer: Option<Renderer> = None;
        let mut retry_egl_at: Option<Instant> = None;
        let audio = AudioPlayer::new();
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
        let mut applied_res_scale = game.settings.graphics.params().resolution_scale;

        log_msg(ANDROID_LOG_INFO, "MW3rust v2.0.0 game thread started");

        loop {
            let timeout_ms = if egl.is_some() && app_active { 1 } else { 100 };
            let (mut fd, mut events, mut data) = (0, 0, ptr::null_mut());
            let ident = ALooper_pollOnce(timeout_ms, &mut fd, &mut events, &mut data);

            if ident == LOOPER_ID_MAIN {
                let mut cmd = 0u8;
                while read(bridge.msg_read, &mut cmd as *mut u8 as *mut c_void, 1) == 1 {
                    match cmd {
                        CMD_WINDOW_CREATED => {
                            let win = bridge.shared.lock().unwrap().pending_window;
                            if !win.is_null() {
                                renderer = None;
                                let scale = game.settings.graphics.params().resolution_scale;
                                egl = EglState::create(win, scale);
                                if egl.is_none() {
                                    retry_egl_at = Some(Instant::now() + Duration::from_millis(250));
                                    log_msg(ANDROID_LOG_ERROR, "EGL/window initialization failed; retrying");
                                }
                                applied_res_scale = scale;
                                if let Some(ref e) = egl {
                                    retry_egl_at = None;
                                    game.gl_version_label = if e.is_gles3 { "GLES 3.0" } else { "GLES 2.0" };
                                    renderer = Renderer::new(&game.map, game.settings.graphics.params().use_mipmaps);
                                    if renderer.is_none() {
                                        log_msg(ANDROID_LOG_ERROR, "Renderer init failed");
                                    }
                                    e.set_swap_interval(game.settings.fps_limit.swap_interval());
                                }
                            }
                            let mut s = bridge.shared.lock().unwrap();
                            s.window_ack = true;
                            bridge.cvar.notify_all();
                        }
                        CMD_WINDOW_DESTROYED => {
                            renderer = None;
                            egl = None;
                            let mut s = bridge.shared.lock().unwrap();
                            s.pending_window = ptr::null_mut();
                            s.window_ack = true;
                            bridge.cvar.notify_all();
                        }
                        CMD_INPUT_CREATED => {
                            if !cur_queue.is_null() {
                                AInputQueue_detachLooper(cur_queue);
                            }
                            cur_queue = bridge.shared.lock().unwrap().pending_input;
                            if !cur_queue.is_null() {
                                AInputQueue_attachLooper(cur_queue, looper, LOOPER_ID_INPUT, ptr::null(), ptr::null_mut());
                            }
                            let mut s = bridge.shared.lock().unwrap();
                            s.input_ack = true;
                            bridge.cvar.notify_all();
                        }
                        CMD_INPUT_DESTROYED => {
                            if !cur_queue.is_null() {
                                AInputQueue_detachLooper(cur_queue);
                                cur_queue = ptr::null_mut();
                            }
                            let mut s = bridge.shared.lock().unwrap();
                            s.pending_input = ptr::null_mut();
                            s.input_ack = true;
                            bridge.cvar.notify_all();
                        }
                        CMD_STATE => {
                            let st = bridge.shared.lock().unwrap().state;
                            app_active = st == STATE_RESUME || st == STATE_START;
                            if !app_active {
                                touch.cancel_all();
                                game.save_settings();
                                game.save_hud();
                                if let Some(ref a) = audio {
                                    a.pause(true);
                                }
                                if game.screen == Screen::Playing {
                                    game.screen = Screen::Paused;
                                }
                            } else {
                                pacer.reset_clock();
                                if let Some(ref a) = audio {
                                    a.pause(false);
                                }
                            }
                        }
                        CMD_DESTROY => {
                            game.save_settings();
                            game.save_hud();
                            drop(renderer);
                            drop(egl);
                            drop(audio);
                            if !cur_queue.is_null() {
                                AInputQueue_detachLooper(cur_queue);
                            }
                            let mut s = bridge.shared.lock().unwrap();
                            s.destroyed_ack = true;
                            bridge.cvar.notify_all();
                            return;
                        }
                        _ => {}
                    }
                }
            }

            if egl.is_none() {
                if let Some(retry_at) = retry_egl_at {
                    if Instant::now() >= retry_at {
                        retry_egl_at = None;
                        let win = bridge.shared.lock().unwrap().pending_window;
                        if !win.is_null() {
                            let scale = game.settings.graphics.params().resolution_scale;
                            egl = EglState::create(win, scale);
                            if let Some(ref e) = egl {
                                game.gl_version_label = if e.is_gles3 { "GLES 3.0" } else { "GLES 2.0" };
                                renderer = Renderer::new(&game.map, game.settings.graphics.params().use_mipmaps);
                                e.set_swap_interval(game.settings.fps_limit.swap_interval());
                                log_msg(ANDROID_LOG_INFO, "EGL/window initialization recovered");
                            } else {
                                retry_egl_at = Some(Instant::now() + Duration::from_millis(500));
                            }
                        }
                    }
                }
            }

            if !cur_queue.is_null() {
                let (w, h) = egl
                    .as_ref()
                    .map(|e| (e.width as f32, e.height as f32))
                    .unwrap_or((1280.0, 720.0));
                let mut event: *mut AInputEvent = ptr::null_mut();
                while AInputQueue_getEvent(cur_queue, &mut event) >= 0 {
                    if AInputQueue_preDispatchEvent(cur_queue, event) != 0 {
                        continue;
                    }
                    let handled = handle_input_event(event, w, h, &mut touch, &mut game, bridge.activity);
                    AInputQueue_finishEvent(cur_queue, event, handled as c_int);
                }
            }

            if game.exit_requested {
                ANativeActivity_finish(bridge.activity);
                game.exit_requested = false;
            }

            if game.settings_dirty {
                game.settings_dirty = false;
                pacer.set_limit(game.settings.fps_limit);
                if let Some(ref a) = audio {
                    a.set_settings(game.settings.audio);
                }
                let new_scale = game.settings.graphics.params().resolution_scale;
                if (new_scale - applied_res_scale).abs() > 0.02 {
                    if let Some(ref mut e) = egl {
                        e.apply_resolution_scale(new_scale);
                        applied_res_scale = new_scale;
                    }
                }
                if let Some(ref e) = egl {
                    e.set_swap_interval(game.settings.fps_limit.swap_interval());
                }
            }

            if app_active {
                if let Some(ref mut e) = egl {
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f32().min(0.05);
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
                    }
                    e.swap();
                    pacer.end_frame();
                } else {
                    std::thread::sleep(Duration::from_millis(16));
                }
            } else {
                last_tick = Instant::now();
            }
        }
    }
}

unsafe fn handle_input_event(
    event: *const AInputEvent,
    w: f32,
    h: f32,
    touch: &mut MultiTouchInput,
    game: &mut Game,
    activity: *mut ANativeActivity,
) -> bool {
    match AInputEvent_getType(event) {
        AINPUT_EVENT_TYPE_MOTION => {
            let action_raw = AMotionEvent_getAction(event);
            let action = action_raw & AMOTION_EVENT_ACTION_MASK;
            let count = AMotionEvent_getPointerCount(event);
            // Map window physical touch coords cleanly when resolution scale < 1.0
            let rects = HudRects::compute(w, h, &game.hud_cfg);
            let (nat_w, nat_h) = (w, h);
            let _ = (nat_w, nat_h);
            let sens = game.active_look_sensitivity(game.ads_blend > 0.35);

            match action {
                AMOTION_EVENT_ACTION_DOWN | AMOTION_EVENT_ACTION_POINTER_DOWN => {
                    let idx = ((action_raw & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK)
                        >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT) as usize;
                    if idx < count {
                        let id = AMotionEvent_getPointerId(event, idx);
                        let x = AMotionEvent_getX(event, idx);
                        let y = AMotionEvent_getY(event, idx);
                        if game.screen == Screen::Playing {
                            let interact_vis = game.mission.context_prompt(game.player_pos).is_some();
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
                        let x = AMotionEvent_getX(event, i);
                        let y = AMotionEvent_getY(event, i);
                        if game.screen == Screen::Playing {
                            touch.pointer_move(id, x, y, &rects, sens);
                        } else {
                            handle_menu_drag(game, x, y, w, h);
                        }
                    }
                }
                AMOTION_EVENT_ACTION_UP | AMOTION_EVENT_ACTION_POINTER_UP => {
                    let idx = ((action_raw & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK)
                        >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT) as usize;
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
                        Screen::MissionSelect | Screen::Loadout | Screen::Credits | Screen::GameOver | Screen::MissionComplete => {
                            game.screen = Screen::Start
                        }
                        Screen::Start => ANativeActivity_finish(activity),
                    }
                    true
                }
                AKEYCODE_W => { touch.k_w = down; true }
                AKEYCODE_A => { touch.k_a = down; true }
                AKEYCODE_S => { touch.k_s = down; true }
                AKEYCODE_D => { touch.k_d = down; true }
                AKEYCODE_SHIFT_LEFT => { touch.k_sprint = down; true }
                AKEYCODE_SPACE if down => { touch.queue_jump(); true }
                AKEYCODE_C if down => { touch.queue_crouch(); true }
                AKEYCODE_R if down => { touch.queue_reload(); true }
                AKEYCODE_Q if down => { touch.queue_switch(); true }
                AKEYCODE_G if down => { touch.queue_frag(); true }
                AKEYCODE_T if down => { touch.queue_tactical(); true }
                AKEYCODE_E if down => { touch.queue_interact(); true }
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
    b.shared.lock().unwrap().state = STATE_START;
    b.send_cmd(CMD_STATE);
}
unsafe extern "C" fn on_resume(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    b.shared.lock().unwrap().state = STATE_RESUME;
    b.send_cmd(CMD_STATE);
}
unsafe extern "C" fn on_pause(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    b.shared.lock().unwrap().state = STATE_PAUSE;
    b.send_cmd(CMD_STATE);
}
unsafe extern "C" fn on_stop(activity: *mut ANativeActivity) {
    let b = bridge_from(activity);
    b.shared.lock().unwrap().state = STATE_STOP;
    b.send_cmd(CMD_STATE);
}
unsafe extern "C" fn on_window_created(activity: *mut ANativeActivity, window: *mut ANativeWindow) {
    let b = bridge_from(activity);
    {
        let mut s = b.shared.lock().unwrap();
        s.pending_window = window;
    }
    b.send_cmd(CMD_WINDOW_CREATED);
}
unsafe extern "C" fn on_window_destroyed(activity: *mut ANativeActivity, _window: *mut ANativeWindow) {
    let b = bridge_from(activity);
    b.send_cmd(CMD_WINDOW_DESTROYED);
}
unsafe extern "C" fn on_input_created(activity: *mut ANativeActivity, queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    {
        let mut s = b.shared.lock().unwrap();
        s.pending_input = queue;
    }
    b.send_cmd(CMD_INPUT_CREATED);
}
unsafe extern "C" fn on_input_destroyed(activity: *mut ANativeActivity, _queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    b.send_cmd(CMD_INPUT_DESTROYED);
}
unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
    let raw = (*activity).instance as *mut Arc<Bridge>;
    if raw.is_null() {
        return;
    }
    let b = (*raw).clone();
    b.shared.lock().unwrap().destroy_requested = true;
    b.send_cmd(CMD_DESTROY);
    // Do not block NativeActivity destroy waiting on the game thread.  The
    // thread acknowledges cleanup over the pipe, and the Arc will be released
    // naturally after it exits.
    let _ = close(b.msg_read);
    let _ = close(b.msg_write);
    (*activity).instance = ptr::null_mut();
}

#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut ANativeActivity,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    ANativeActivity_setWindowFlags(activity, AWINDOW_FLAG_KEEP_SCREEN_ON | AWINDOW_FLAG_FULLSCREEN, 0);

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
        log_msg(ANDROID_LOG_ERROR, "pipe2 failed");
        return;
    }

    let bridge = Arc::new(Bridge {
        activity,
        storage_dir,
        msg_read: fds[0],
        msg_write: fds[1],
        shared: Mutex::new(Shared {
            pending_window: ptr::null_mut(),
            pending_input: ptr::null_mut(),
            state: STATE_START,
            destroy_requested: false,
            window_ack: false,
            input_ack: false,
            destroyed_ack: false,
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
    cb.on_native_window_destroyed = Some(on_window_destroyed);
    cb.on_input_queue_created = Some(on_input_created);
    cb.on_input_queue_destroyed = Some(on_input_destroyed);

    let raw = Arc::into_raw(Arc::clone(&bridge));
    (*activity).instance = raw as *mut c_void;

    let _ = std::thread::Builder::new()
        .name("mw3rust-game".into())
        .spawn(move || run_game_loop(bridge));
}
