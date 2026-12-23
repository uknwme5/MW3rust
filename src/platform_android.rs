//! Pure-native Android `NativeActivity` backend for MW3rust.
//!
//! - Exports `ANativeActivity_onCreate`.
//! - Loads EGL dynamically via `dlopen("libEGL.so")` (zero NDK headers required).
//! - Drives hardware-accelerated OpenGL ES 2.0 rendering (`crate::renderer::Renderer`).
//! - Drives real-time procedural audio via OpenSL ES (`crate::audio_android::AudioPlayer`).
//! - Tracks simultaneous multi-touch pointers by pointer ID for fluid FPS controls.

#![allow(non_camel_case_types, non_snake_case, dead_code, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::app::{Game, HudLayout, InputState, Screen};
use crate::audio::SoundEvent;
use crate::audio_android::AudioPlayer;
use crate::math::{clamp, Vec2};
use crate::renderer::Renderer;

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
const AKEY_EVENT_ACTION_UP: c_int = 1;
const AKEYCODE_BACK: c_int = 4;
const AKEYCODE_W: c_int = 51;
const AKEYCODE_A: c_int = 29;
const AKEYCODE_S: c_int = 47;
const AKEYCODE_D: c_int = 32;
const AKEYCODE_SPACE: c_int = 62;
const AKEYCODE_C: c_int = 31;
const AKEYCODE_R: c_int = 46;
const AKEYCODE_G: c_int = 35;
const AKEYCODE_Q: c_int = 45;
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

// EGL constants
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
const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;
const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
const EGL_NONE: EGLint = 0x3038;

const RTLD_LAZY: c_int = 1;

// ---------------------------------------------------------------------------
// NDK structs & externs
// ---------------------------------------------------------------------------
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
    pub on_content_rect_changed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *const ARect)>,
    pub on_configuration_changed: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub on_low_memory: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
}

#[repr(C)]
pub struct ARect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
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
// Dynamic EGL loader
// ---------------------------------------------------------------------------
struct Egl {
    eglGetDisplay: unsafe extern "C" fn(*mut c_void) -> EGLDisplay,
    eglInitialize: unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> EGLBoolean,
    eglChooseConfig:
        unsafe extern "C" fn(EGLDisplay, *const EGLint, *mut EGLConfig, EGLint, *mut EGLint) -> EGLBoolean,
    eglGetConfigAttrib: unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLint, *mut EGLint) -> EGLBoolean,
    eglCreateWindowSurface:
        unsafe extern "C" fn(EGLDisplay, EGLConfig, *mut c_void, *const EGLint) -> EGLSurface,
    eglCreateContext:
        unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLContext, *const EGLint) -> EGLContext,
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
    width: i32,
    height: i32,
}

impl EglState {
    fn create(window: *mut ANativeWindow) -> Option<Self> {
        let egl = Egl::load()?;
        unsafe {
            let display = (egl.eglGetDisplay)(EGL_DEFAULT_DISPLAY);
            if display == EGL_NO_DISPLAY {
                return None;
            }
            let mut maj = 0;
            let mut min = 0;
            if (egl.eglInitialize)(display, &mut maj, &mut min) == 0 {
                return None;
            }
            let attribs = [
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
            let mut config: EGLConfig = ptr::null_mut();
            let mut num_configs = 0;
            if (egl.eglChooseConfig)(display, attribs.as_ptr(), &mut config, 1, &mut num_configs) == 0
                || num_configs < 1
            {
                return None;
            }
            let mut format = 0;
            (egl.eglGetConfigAttrib)(display, config, EGL_NATIVE_VISUAL_ID, &mut format);
            let _ = ANativeWindow_setBuffersGeometry(window, 0, 0, format);

            let surface = (egl.eglCreateWindowSurface)(display, config, window as *mut c_void, ptr::null());
            if surface == EGL_NO_SURFACE {
                return None;
            }
            let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
            let context = (egl.eglCreateContext)(display, config, EGL_NO_CONTEXT, ctx_attribs.as_ptr());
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
            let mut w = 0;
            let mut h = 0;
            (egl.eglQuerySurface)(display, surface, EGL_WIDTH, &mut w);
            (egl.eglQuerySurface)(display, surface, EGL_HEIGHT, &mut h);
            Some(Self {
                egl,
                display,
                surface,
                context,
                width: w.max(1),
                height: h.max(1),
            })
        }
    }

    fn update_size(&mut self) {
        unsafe {
            let mut w = 0;
            let mut h = 0;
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

// ---------------------------------------------------------------------------
// Multi-touch pointer controller
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PointerRole {
    Joystick,
    Look,
    Fire,
    Ads,
    None,
}

#[derive(Default)]
struct TouchState {
    joy_id: Option<i32>,
    joy_axis: Vec2,
    look_id: Option<i32>,
    look_last: Vec2,
    look_delta: Vec2,
    fire_id: Option<i32>,
    ads_id: Option<i32>,
    ads_latched: bool,
    jump_q: bool,
    crouch_q: bool,
    reload_q: bool,
    switch_q: bool,
    frag_q: bool,
    pause_q: bool,
    // Keyboard fallback
    k_w: bool,
    k_a: bool,
    k_s: bool,
    k_d: bool,
}

impl TouchState {
    fn clear_pointers(&mut self) {
        self.joy_id = None;
        self.joy_axis = Vec2::new(0.0, 0.0);
        self.look_id = None;
        self.fire_id = None;
        self.ads_id = None;
    }

    fn pointer_down(&mut self, id: i32, x: f32, y: f32, w: f32, h: f32, game: &mut Game) {
        let l = HudLayout::compute(w, h);
        match game.screen {
            Screen::Start => {
                if l.menu_play.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.start_new_match();
                } else if l.menu_credits.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.screen = Screen::Credits;
                }
            }
            Screen::Credits => {
                if l.credits_back.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.screen = Screen::Start;
                }
            }
            Screen::Paused => {
                if l.pause_resume.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.screen = Screen::Playing;
                } else if l.pause_restart.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.start_new_match();
                } else if l.pause_menu.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.screen = Screen::Start;
                }
            }
            Screen::GameOver => {
                if l.over_retry.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.start_new_match();
                } else if l.over_menu.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.screen = Screen::Start;
                }
            }
            Screen::Playing => {
                if l.btn_pause.contains(x, y) {
                    self.pause_q = true;
                } else if l.btn_restart.contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.start_new_match();
                } else if l.btn_fire.contains(x, y) {
                    self.fire_id = Some(id);
                } else if l.btn_ads.contains(x, y) {
                    self.ads_id = Some(id);
                } else if l.btn_reload.contains(x, y) {
                    self.reload_q = true;
                } else if l.btn_jump.contains(x, y) {
                    self.jump_q = true;
                } else if l.btn_crouch.contains(x, y) {
                    self.crouch_q = true;
                } else if l.btn_switch.contains(x, y) {
                    self.switch_q = true;
                } else if l.btn_frag.contains(x, y) {
                    self.frag_q = true;
                } else if x < w * 0.44 && y > h * 0.25 && self.joy_id.is_none() {
                    self.joy_id = Some(id);
                    self.update_joy(x, y, &l);
                } else if self.look_id.is_none() {
                    self.look_id = Some(id);
                    self.look_last = Vec2::new(x, y);
                }
            }
        }
    }

    fn pointer_move(&mut self, id: i32, x: f32, y: f32, w: f32, h: f32) {
        let l = HudLayout::compute(w, h);
        if self.joy_id == Some(id) {
            self.update_joy(x, y, &l);
        } else if self.look_id == Some(id) {
            let dx = x - self.look_last.x;
            let dy = y - self.look_last.y;
            self.look_last = Vec2::new(x, y);
            let sens = 0.0046 * (480.0 / w.min(h).max(320.0)).clamp(0.45, 1.35);
            self.look_delta.x -= dx * sens;
            self.look_delta.y -= dy * sens * 0.85;
        }
    }

    fn pointer_up(&mut self, id: i32) {
        if self.joy_id == Some(id) {
            self.joy_id = None;
            self.joy_axis = Vec2::new(0.0, 0.0);
        }
        if self.look_id == Some(id) {
            self.look_id = None;
        }
        if self.fire_id == Some(id) {
            self.fire_id = None;
        }
        if self.ads_id == Some(id) {
            self.ads_id = None;
        }
    }

    fn update_joy(&mut self, x: f32, y: f32, l: &HudLayout) {
        let dx = (x - l.joy_center.x) / l.joy_radius.max(1.0);
        let dy = (l.joy_center.y - y) / l.joy_radius.max(1.0);
        let v = Vec2::new(dx, dy);
        let m = v.len();
        self.joy_axis = if m > 1.0 {
            Vec2::new(v.x / m, v.y / m)
        } else if m < 0.08 {
            Vec2::new(0.0, 0.0)
        } else {
            v
        };
    }

    fn drain_input(&mut self, game: &mut Game) -> InputState {
        let mut mv = self.joy_axis;
        if self.k_w { mv.y += 1.0; }
        if self.k_s { mv.y -= 1.0; }
        if self.k_d { mv.x += 1.0; }
        if self.k_a { mv.x -= 1.0; }
        mv.x = clamp(mv.x, -1.0, 1.0);
        mv.y = clamp(mv.y, -1.0, 1.0);

        game.joy_active = self.joy_id.is_some();
        game.joy_knob = self.joy_axis;

        let ads_active = self.ads_id.is_some() || self.ads_latched;
        let inp = InputState {
            move_axis: mv,
            look_delta: self.look_delta,
            fire: self.fire_id.is_some(),
            ads: ads_active,
            jump_pressed: std::mem::take(&mut self.jump_q),
            crouch_toggle: std::mem::take(&mut self.crouch_q),
            reload_pressed: std::mem::take(&mut self.reload_q),
            switch_pressed: std::mem::take(&mut self.switch_q),
            frag_pressed: std::mem::take(&mut self.frag_q),
            pause_pressed: std::mem::take(&mut self.pause_q),
        };
        self.look_delta = Vec2::new(0.0, 0.0);
        inp
    }
}

// ---------------------------------------------------------------------------
// Game thread main loop
// ---------------------------------------------------------------------------
fn run_game_loop(bridge: Arc<Bridge>) {
    unsafe {
        let looper = ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
        let _ = ALooper_addFd(
            looper,
            bridge.msg_read,
            LOOPER_ID_MAIN,
            ALOOPER_EVENT_INPUT,
            ptr::null(),
            ptr::null_mut(),
        );

        let mut cur_queue: *mut AInputQueue = ptr::null_mut();
        let mut egl: Option<EglState> = None;
        let mut renderer: Option<Renderer> = None;
        let audio = AudioPlayer::new();
        let mut game = Game::new();
        let mut touch = TouchState::default();
        let mut app_active = true;
        let mut last_tick = Instant::now();

        log_msg(ANDROID_LOG_INFO, "MW3rust game thread started");

        loop {
            let timeout_ms = if egl.is_some() && app_active { 1 } else { 100 };
            let mut fd = 0;
            let mut events = 0;
            let mut data = ptr::null_mut();
            let ident = ALooper_pollOnce(timeout_ms, &mut fd, &mut events, &mut data);

            if ident == LOOPER_ID_MAIN {
                let mut cmd = 0u8;
                while read(bridge.msg_read, &mut cmd as *mut u8 as *mut c_void, 1) == 1 {
                    match cmd {
                        CMD_WINDOW_CREATED => {
                            let win = {
                                let s = bridge.shared.lock().unwrap();
                                s.pending_window
                            };
                            if !win.is_null() {
                                renderer = None;
                                egl = EglState::create(win);
                                if egl.is_some() {
                                    renderer = Renderer::new(&game.map);
                                    if renderer.is_none() {
                                        log_msg(ANDROID_LOG_ERROR, "Renderer init failed");
                                    }
                                } else {
                                    log_msg(ANDROID_LOG_ERROR, "EGL init failed");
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
                            let q = {
                                let s = bridge.shared.lock().unwrap();
                                s.pending_input
                            };
                            cur_queue = q;
                            if !cur_queue.is_null() {
                                AInputQueue_attachLooper(
                                    cur_queue,
                                    looper,
                                    LOOPER_ID_INPUT,
                                    ptr::null(),
                                    ptr::null_mut(),
                                );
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
                                touch.clear_pointers();
                                if let Some(ref a) = audio {
                                    a.pause(true);
                                }
                                if game.screen == Screen::Playing {
                                    game.screen = Screen::Paused;
                                }
                            } else if let Some(ref a) = audio {
                                a.pause(false);
                            }
                        }
                        CMD_DESTROY => {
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

            if app_active {
                if let Some(ref mut e) = egl {
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f32().min(0.05);
                    last_tick = now;

                    let inp = touch.drain_input(&mut game);
                    game.step(dt, &inp);

                    if let Some(ref a) = audio {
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
    touch: &mut TouchState,
    game: &mut Game,
    activity: *mut ANativeActivity,
) -> bool {
    match AInputEvent_getType(event) {
        AINPUT_EVENT_TYPE_MOTION => {
            let action_raw = AMotionEvent_getAction(event);
            let action = action_raw & AMOTION_EVENT_ACTION_MASK;
            let count = AMotionEvent_getPointerCount(event);
            match action {
                AMOTION_EVENT_ACTION_DOWN | AMOTION_EVENT_ACTION_POINTER_DOWN => {
                    let idx = ((action_raw & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK)
                        >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT) as usize;
                    if idx < count {
                        let id = AMotionEvent_getPointerId(event, idx);
                        let x = AMotionEvent_getX(event, idx);
                        let y = AMotionEvent_getY(event, idx);
                        touch.pointer_down(id, x, y, w, h, game);
                    }
                }
                AMOTION_EVENT_ACTION_MOVE => {
                    for i in 0..count {
                        let id = AMotionEvent_getPointerId(event, i);
                        let x = AMotionEvent_getX(event, i);
                        let y = AMotionEvent_getY(event, i);
                        touch.pointer_move(id, x, y, w, h);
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
                    touch.clear_pointers();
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
                    match game.screen {
                        Screen::Playing => game.screen = Screen::Paused,
                        Screen::Paused => game.screen = Screen::Playing,
                        Screen::Credits => game.screen = Screen::Start,
                        Screen::GameOver => game.screen = Screen::Start,
                        Screen::Start => ANativeActivity_finish(activity),
                    }
                    true
                }
                AKEYCODE_W => { touch.k_w = down; true }
                AKEYCODE_A => { touch.k_a = down; true }
                AKEYCODE_S => { touch.k_s = down; true }
                AKEYCODE_D => { touch.k_d = down; true }
                AKEYCODE_SPACE if down => { touch.jump_q = true; true }
                AKEYCODE_C if down => { touch.crouch_q = true; true }
                AKEYCODE_R if down => { touch.reload_q = true; true }
                AKEYCODE_Q if down => { touch.switch_q = true; true }
                AKEYCODE_G if down => { touch.frag_q = true; true }
                _ => false,
            }
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// NativeActivity callbacks & entry point
// ---------------------------------------------------------------------------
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
        s.window_ack = false;
    }
    b.send_cmd(CMD_WINDOW_CREATED);
    let mut s = b.shared.lock().unwrap();
    while !s.window_ack {
        s = b.cvar.wait(s).unwrap();
    }
}

unsafe extern "C" fn on_window_destroyed(activity: *mut ANativeActivity, _window: *mut ANativeWindow) {
    let b = bridge_from(activity);
    {
        let mut s = b.shared.lock().unwrap();
        s.window_ack = false;
    }
    b.send_cmd(CMD_WINDOW_DESTROYED);
    let mut s = b.shared.lock().unwrap();
    while !s.window_ack {
        s = b.cvar.wait(s).unwrap();
    }
}

unsafe extern "C" fn on_input_created(activity: *mut ANativeActivity, queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    {
        let mut s = b.shared.lock().unwrap();
        s.pending_input = queue;
        s.input_ack = false;
    }
    b.send_cmd(CMD_INPUT_CREATED);
    let mut s = b.shared.lock().unwrap();
    while !s.input_ack {
        s = b.cvar.wait(s).unwrap();
    }
}

unsafe extern "C" fn on_input_destroyed(activity: *mut ANativeActivity, _queue: *mut AInputQueue) {
    let b = bridge_from(activity);
    {
        let mut s = b.shared.lock().unwrap();
        s.input_ack = false;
    }
    b.send_cmd(CMD_INPUT_DESTROYED);
    let mut s = b.shared.lock().unwrap();
    while !s.input_ack {
        s = b.cvar.wait(s).unwrap();
    }
}

unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
    let raw = (*activity).instance as *mut Arc<Bridge>;
    if raw.is_null() {
        return;
    }
    let b = (*raw).clone();
    b.shared.lock().unwrap().destroy_requested = true;
    b.send_cmd(CMD_DESTROY);
    let mut s = b.shared.lock().unwrap();
    while !s.destroyed_ack {
        s = b.cvar.wait(s).unwrap();
    }
    let _ = close(b.msg_read);
    let _ = close(b.msg_write);
    drop(Box::from_raw(raw));
    (*activity).instance = ptr::null_mut();
}

#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut ANativeActivity,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    ANativeActivity_setWindowFlags(activity, AWINDOW_FLAG_KEEP_SCREEN_ON | AWINDOW_FLAG_FULLSCREEN, 0);

    let mut fds = [0 as c_int; 2];
    if pipe2(fds.as_mut_ptr(), O_NONBLOCK | O_CLOEXEC) != 0 {
        log_msg(ANDROID_LOG_ERROR, "pipe2 failed");
        return;
    }

    let bridge = Arc::new(Bridge {
        activity,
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
