//! Upgraded OpenGL ES 3.0 / 2.0 renderer loaded dynamically via `dlopen`
//! (`libGLESv2.so`). Features mipmapped 128x128 albedo + normal maps, Blinn-Phong
//! specular highlights, 4 bounded dynamic lights, atmospheric fog, ACES-style
//! filmic colour grading, frustum culling, bullet decals, detailed human
//! soldiers, gloved first-person viewmodels, and original tactical glass HUD.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;

use crate::ai::Bot;
use crate::app::{Game, Rect, Screen, SettingsTab};
use crate::ballistics::{ProjectileKind, WeaponKind};
use crate::config::{GraphicsPreset, HudElementId};
use crate::font::{glyph, text_width};
use crate::geometry::{push_box_xform, push_prop, push_soldier, push_viewmodel, Vert3D};
use crate::input::{ButtonCircle, HudRects};
use crate::map::{Map, MAP_HALF_X, MAP_MAX_Z, MAP_MIN_Z};
use crate::math::{clamp, lerp, yaw_pitch_forward, Aabb, Mat4, Vec2, Vec3};
use crate::mission::MissionState;
use crate::models::{Model, transform_model_vertices};
use crate::textures::{generate_all, TEX_COUNT, TEX_SIZE};
use crate::ui::MenuRects;

type GLenum = u32;
type GLboolean = u8;
type GLbitfield = u32;
type GLint = i32;
type GLuint = u32;
type GLsizei = i32;
type GLfloat = f32;
type GLchar = c_char;
type GLsizeiptr = isize;

const GL_DEPTH_BUFFER_BIT: GLbitfield = 0x0000_0100;
const GL_COLOR_BUFFER_BIT: GLbitfield = 0x0000_4000;
const GL_TRIANGLES: GLenum = 0x0004;
const GL_SRC_ALPHA: GLenum = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
const GL_BACK: GLenum = 0x0405;
const GL_CULL_FACE: GLenum = 0x0B44;
const GL_DEPTH_TEST: GLenum = 0x0B71;
const GL_BLEND: GLenum = 0x0BE2;
const GL_TEXTURE_2D: GLenum = 0x0DE1;
const GL_UNSIGNED_BYTE: GLenum = 0x1401;
const GL_FLOAT: GLenum = 0x1406;
const GL_RGBA: GLenum = 0x1908;
const GL_LINEAR: GLint = 0x2601;
const GL_LINEAR_MIPMAP_LINEAR: GLint = 0x2703;
const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
const GL_REPEAT: GLint = 0x2901;
const GL_TEXTURE0: GLenum = 0x84C0;
const GL_TEXTURE1: GLenum = 0x84C1;
const GL_TEXTURE2: GLenum = 0x84C2;
const GL_ARRAY_BUFFER: GLenum = 0x8892;
const GL_STATIC_DRAW: GLenum = 0x88E4;
const GL_DYNAMIC_DRAW: GLenum = 0x88E8;
const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
const GL_VERTEX_SHADER: GLenum = 0x8B31;
const GL_COMPILE_STATUS: GLenum = 0x8B81;
const GL_LINK_STATUS: GLenum = 0x8B82;
const GL_INFO_LOG_LENGTH: GLenum = 0x8B84;
const GL_VENDOR: GLenum = 0x1F00;
const GL_RENDERER: GLenum = 0x1F01;
const GL_VERSION: GLenum = 0x1F02;

// Framebuffer objects (core in both GLES 2.0 and 3.0) — used for shadow maps.
const GL_FRAMEBUFFER: GLenum = 0x8D40;
const GL_COLOR_ATTACHMENT0: GLenum = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: GLenum = 0x8CD5;
const GL_CLAMP_TO_EDGE: GLenum = 0x812F;

const RTLD_LAZY: c_int = 1;

extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[derive(Clone, Copy)]
struct Gl {
    glViewport: unsafe extern "C" fn(GLint, GLint, GLsizei, GLsizei),
    glClearColor: unsafe extern "C" fn(GLfloat, GLfloat, GLfloat, GLfloat),
    glClear: unsafe extern "C" fn(GLbitfield),
    glEnable: unsafe extern "C" fn(GLenum),
    glDisable: unsafe extern "C" fn(GLenum),
    glCullFace: unsafe extern "C" fn(GLenum),
    glBlendFunc: unsafe extern "C" fn(GLenum, GLenum),
    glDepthMask: unsafe extern "C" fn(GLboolean),
    glCreateShader: unsafe extern "C" fn(GLenum) -> GLuint,
    glShaderSource: unsafe extern "C" fn(GLuint, GLsizei, *const *const GLchar, *const GLint),
    glCompileShader: unsafe extern "C" fn(GLuint),
    glGetShaderiv: unsafe extern "C" fn(GLuint, GLenum, *mut GLint),
    glGetShaderInfoLog: Option<unsafe extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar)>,
    glGetString: Option<unsafe extern "C" fn(GLenum) -> *const c_char>,
    glDeleteShader: unsafe extern "C" fn(GLuint),
    glCreateProgram: unsafe extern "C" fn() -> GLuint,
    glAttachShader: unsafe extern "C" fn(GLuint, GLuint),
    glBindAttribLocation: unsafe extern "C" fn(GLuint, GLuint, *const GLchar),
    glLinkProgram: unsafe extern "C" fn(GLuint),
    glGetProgramiv: unsafe extern "C" fn(GLuint, GLenum, *mut GLint),
    glGetProgramInfoLog: Option<unsafe extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar)>,
    glUseProgram: unsafe extern "C" fn(GLuint),
    glDeleteProgram: unsafe extern "C" fn(GLuint),
    glGetUniformLocation: unsafe extern "C" fn(GLuint, *const GLchar) -> GLint,
    glUniform1i: unsafe extern "C" fn(GLint, GLint),
    glUniform1f: unsafe extern "C" fn(GLint, GLfloat),
    glUniform3f: unsafe extern "C" fn(GLint, GLfloat, GLfloat, GLfloat),
    glUniformMatrix4fv: unsafe extern "C" fn(GLint, GLsizei, GLboolean, *const GLfloat),
    glGenBuffers: unsafe extern "C" fn(GLsizei, *mut GLuint),
    glBindBuffer: unsafe extern "C" fn(GLenum, GLuint),
    glBufferData: unsafe extern "C" fn(GLenum, GLsizeiptr, *const c_void, GLenum),
    glDeleteBuffers: unsafe extern "C" fn(GLsizei, *const GLuint),
    glEnableVertexAttribArray: unsafe extern "C" fn(GLuint),
    glDisableVertexAttribArray: unsafe extern "C" fn(GLuint),
    glVertexAttribPointer: unsafe extern "C" fn(GLuint, GLint, GLenum, GLboolean, GLsizei, *const c_void),
    glGenTextures: unsafe extern "C" fn(GLsizei, *mut GLuint),
    glBindTexture: unsafe extern "C" fn(GLenum, GLuint),
    glActiveTexture: unsafe extern "C" fn(GLenum),
    glTexImage2D: unsafe extern "C" fn(GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, *const c_void),
    glTexParameteri: unsafe extern "C" fn(GLenum, GLenum, GLint),
    glGenerateMipmap: Option<unsafe extern "C" fn(GLenum)>,
    glDeleteTextures: unsafe extern "C" fn(GLsizei, *const GLuint),
    glDrawArrays: unsafe extern "C" fn(GLenum, GLint, GLsizei),

    // Framebuffer object functions (shadow maps).
    glGenFramebuffers: unsafe extern "C" fn(GLsizei, *mut GLuint),
    glBindFramebuffer: unsafe extern "C" fn(GLenum, GLuint),
    glFramebufferTexture2D: unsafe extern "C" fn(GLenum, GLenum, GLenum, GLuint, GLint),
    glCheckFramebufferStatus: unsafe extern "C" fn(GLenum) -> GLenum,
    glDeleteFramebuffers: unsafe extern "C" fn(GLsizei, *const GLuint),
}

unsafe fn load_sym<T: Copy>(lib: *mut c_void, name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    let p = dlsym(lib, c.as_ptr());
    if p.is_null() {
        return None;
    }
    Some(std::mem::transmute_copy(&p))
}

impl Gl {
    fn load() -> Option<Self> {
        unsafe {
            let name = CString::new("libGLESv2.so").ok()?;
            let lib = dlopen(name.as_ptr(), RTLD_LAZY);
            if lib.is_null() {
                return None;
            }
            macro_rules! sym {
                ($s:ident) => {
                    load_sym(lib, stringify!($s))?
                };
            }
            Some(Self {
                glViewport: sym!(glViewport),
                glClearColor: sym!(glClearColor),
                glClear: sym!(glClear),
                glEnable: sym!(glEnable),
                glDisable: sym!(glDisable),
                glCullFace: sym!(glCullFace),
                glBlendFunc: sym!(glBlendFunc),
                glDepthMask: sym!(glDepthMask),
                glCreateShader: sym!(glCreateShader),
                glShaderSource: sym!(glShaderSource),
                glCompileShader: sym!(glCompileShader),
                glGetShaderiv: sym!(glGetShaderiv),
                glGetShaderInfoLog: load_sym(lib, "glGetShaderInfoLog"),
                glGetString: load_sym(lib, "glGetString"),
                glDeleteShader: sym!(glDeleteShader),
                glCreateProgram: sym!(glCreateProgram),
                glAttachShader: sym!(glAttachShader),
                glBindAttribLocation: sym!(glBindAttribLocation),
                glLinkProgram: sym!(glLinkProgram),
                glGetProgramiv: sym!(glGetProgramiv),
                glGetProgramInfoLog: load_sym(lib, "glGetProgramInfoLog"),
                glUseProgram: sym!(glUseProgram),
                glDeleteProgram: sym!(glDeleteProgram),
                glGetUniformLocation: sym!(glGetUniformLocation),
                glUniform1i: sym!(glUniform1i),
                glUniform1f: sym!(glUniform1f),
                glUniform3f: sym!(glUniform3f),
                glUniformMatrix4fv: sym!(glUniformMatrix4fv),
                glGenBuffers: sym!(glGenBuffers),
                glBindBuffer: sym!(glBindBuffer),
                glBufferData: sym!(glBufferData),
                glDeleteBuffers: sym!(glDeleteBuffers),
                glEnableVertexAttribArray: sym!(glEnableVertexAttribArray),
                glDisableVertexAttribArray: sym!(glDisableVertexAttribArray),
                glVertexAttribPointer: sym!(glVertexAttribPointer),
                glGenTextures: sym!(glGenTextures),
                glBindTexture: sym!(glBindTexture),
                glActiveTexture: sym!(glActiveTexture),
                glTexImage2D: sym!(glTexImage2D),
                glTexParameteri: sym!(glTexParameteri),
                glGenerateMipmap: load_sym(lib, "glGenerateMipmap"),
                glDeleteTextures: sym!(glDeleteTextures),
                glDrawArrays: sym!(glDrawArrays),

                glGenFramebuffers: sym!(glGenFramebuffers),
                glBindFramebuffer: sym!(glBindFramebuffer),
                glFramebufferTexture2D: sym!(glFramebufferTexture2D),
                glCheckFramebufferStatus: sym!(glCheckFramebufferStatus),
                glDeleteFramebuffers: sym!(glDeleteFramebuffers),
            })
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vert2D {
    pos: [f32; 2],
    col: [f32; 4],
}

// MW2019-inspired GLSL ES 1.00 shader (runs cleanly on BOTH OpenGL ES 2.0 & 3.0!)
const VS_3D: &str = r#"
attribute vec3 aPos;
attribute vec3 aNorm;
attribute vec2 aUv;
attribute vec4 aCol;

uniform mat4 uMvp;
// Shared uniforms/varyings are explicitly mediump in BOTH stages so they
// always match on strict GLES2 drivers (e.g. PowerVR rejects link on mismatch).
uniform mediump vec3 uCamPos;
uniform mediump float uFogDensity;
uniform mediump float uUnlit;

varying mediump vec3 vWorldPos;
varying mediump vec3 vNorm;
varying mediump vec2 vUv;
varying mediump vec4 vCol;
varying mediump float vFog;

void main() {
    gl_Position = uMvp * vec4(aPos, 1.0);
    vWorldPos = aPos;
    vNorm = aNorm;
    vUv = aUv;
    vCol = aCol;
    if (uUnlit > 0.5) {
        vFog = 0.0;
    } else {
        float d = length(aPos - uCamPos);
        vFog = clamp((d - 14.0) / 56.0 * uFogDensity, 0.0, 0.78);
    }
}
"#;

const FS_3D: &str = r#"
precision mediump float;
varying mediump vec3 vWorldPos;
varying mediump vec3 vNorm;
varying mediump vec2 vUv;
varying mediump vec4 vCol;
varying mediump float vFog;

uniform sampler2D uTex;
uniform sampler2D uNormTex;
uniform float uUseTex;
uniform mediump float uUnlit;
uniform float uSpecular;
uniform float uRoughness;
uniform float uMetallic;
uniform float uPostGrade;
uniform float uDesaturate;
uniform mediump vec3 uCamPos;

// Directional shadow mapping (sampled in the main pass).
uniform mat4 uShadowMvp;
uniform sampler2D uShadowTex;
uniform float uShadowEnable;
uniform mediump float uViewModel; // 1.0 = camera-space viewmodel pass
uniform mediump float uFill;      // extra ambient fill for loaded models

uniform vec3 uLPos0;
uniform vec3 uLCol0;
uniform float uLInt0;
uniform vec3 uLPos1;
uniform vec3 uLCol1;
uniform float uLInt1;
uniform vec3 uLPos2;
uniform vec3 uLCol2;
uniform float uLInt2;
uniform vec3 uLPos3;
uniform vec3 uLCol3;
uniform float uLInt3;

vec3 pointLight(vec3 p, vec3 n, vec3 lp, vec3 lc, float li) {
    if (li <= 0.01) return vec3(0.0);
    vec3 d = lp - p;
    float dist = length(d);
    float att = li / (1.0 + dist * dist * 0.34);
    float diff = max(dot(n, d / max(dist, 0.001)), 0.16);
    return lc * (att * diff);
}

void main() {
    vec4 tex = (uUseTex > 0.5) ? texture2D(uTex, vUv) : vec4(1.0);
    if (uUnlit > 0.5) {
        gl_FragColor = vec4(tex.rgb * vCol.rgb, tex.a * vCol.a);
        return;
    }

    vec3 n = normalize(vNorm);
    // Subtle normal-map perturbation for realistic masonry, asphalt & wood relief
    if (uUseTex > 0.5) {
        vec3 nm = texture2D(uNormTex, vUv).rgb * 2.0 - 1.0;
        vec3 upRef = abs(n.y) > 0.85 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
        vec3 tangent = normalize(cross(upRef, n));
        vec3 bitan = cross(n, tangent);
        n = normalize(n + (tangent * nm.x + bitan * nm.y) * 0.52);
    }

    bool vm = uViewModel > 0.5;
    // Viewmodel normals are camera-space: use a camera-space key light.
    vec3 sunDir = vm ? normalize(vec3(-0.40, 0.70, 0.60))
                     : normalize(vec3(0.38, 0.82, 0.42));
    float ndl = max(dot(n, sunDir), 0.0);
    float hemi = 0.5 + 0.5 * n.y;
    // Warm-to-slate desaturated military overcast lighting
    vec3 amb = mix(vec3(0.24, 0.25, 0.24), vec3(0.48, 0.52, 0.56), hemi);
    vec3 light = amb + vec3(0.92, 0.85, 0.72) * (ndl * 0.68);
    // Ambient fill for loaded models (enemy soldiers / viewmodel)
    light += vec3(0.90, 0.94, 1.00) * uFill;

    if (!vm) {
        // Subtle corner/height AO grounding
        float ao = clamp(0.76 + 0.24 * (vWorldPos.y * 0.6), 0.76, 1.0);
        light *= ao;

        // Up to 4 bounded dynamic lights (muzzle flash, explosion, tactical lights, flare)
        light += pointLight(vWorldPos, n, uLPos0, uLCol0, uLInt0);
        light += pointLight(vWorldPos, n, uLPos1, uLCol1, uLInt1);
        light += pointLight(vWorldPos, n, uLPos2, uLCol2, uLInt2);
        light += pointLight(vWorldPos, n, uLPos3, uLCol3, uLInt3);
    }

    // Directional shadow: fragment is in shadow if it is farther from the light
    // than the shadow map stores at that screen position (plus a small bias).
    if (uShadowEnable > 0.5 && !vm) {
        vec4 lsp = uShadowMvp * vec4(vWorldPos, 1.0);
        if (lsp.w > 0.01) {
            lsp /= lsp.w;
            vec2 suv = lsp.xy * 0.5 + 0.5;
            float sdepth = lsp.z;
            float smap = texture2D(uShadowTex, suv).r;
            float bias = 0.007;
            float inside = (suv.x >= 0.0 && suv.x <= 1.0 && suv.y >= 0.0 && suv.y <= 1.0)
                ? 1.0 : 0.0;
            float shadow = (inside > 0.5 && sdepth > smap + bias) ? 0.45 : 1.0;
            light *= shadow;
        }
    }

    vec3 rgb = tex.rgb * vCol.rgb * min(light, vec3(1.95));
    // Pure metals have no diffuse: add a cheap sky/ground environment term.
    vec3 envCol = mix(vec3(0.55), tex.rgb * vCol.rgb, 0.5);
    rgb += envCol * uMetallic * (0.14 + 0.30 * hemi);

    // Blinn-Phong specular with metallic/roughness PBR distinction:
    //   metal    -> coloured, sharp highlight  (gun receiver, barrel, helmet)
    //   dielectric -> white, broad dim highlight (matte military fabric, vest)
    if (uSpecular > 0.5) {
        vec3 vdir = normalize(uCamPos - vWorldPos);
        vec3 hvec = normalize(sunDir + vdir);
        float ndh = max(dot(n, hvec), 0.0);
        float spec0 = mix(0.04, 1.0, uMetallic);          // Fresnel at normal incidence
        vec3  specCol = mix(vec3(0.04), tex.rgb, uMetallic); // metal tints by albedo
        float rough = clamp(uRoughness, 0.05, 1.0);
        float exp = max(8.0, 90.0 * (1.0 - rough) * (1.0 - rough));
        float spec = pow(ndh, exp);
        rgb += specCol * spec * spec0 * (1.0 - rough * 0.5);
    }

    // Atmospheric fog (overcast warm-slate horizon)
    vec3 fogCol = vec3(0.56, 0.60, 0.60);
    rgb = mix(rgb, fogCol, vFog);

    // Filmic ACES-like tone mapping & subtle cool-slate colour grade
    if (uPostGrade > 0.5) {
        rgb = (rgb * (2.51 * rgb + 0.03)) / (rgb * (2.43 * rgb + 0.59) + 0.14);
        rgb = mix(rgb, rgb * vec3(0.95, 0.99, 1.02), 0.35);
    }
    if (uDesaturate > 0.01) {
        float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
        rgb = mix(rgb, vec3(lum * 0.95, lum * 0.98, lum * 1.05), uDesaturate);
    }

    gl_FragColor = vec4(clamp(rgb, 0.0, 1.0), tex.a * vCol.a);
}
"#;

// ---------------------------------------------------------------------------
// Directional shadow map shaders (ES 2.0 / 3.0 compatible).
// Renders scene depth from the light's POV into a colour texture; the main
// pass samples it for hard shadowing. Gracefully disabled if FBO creation
// fails (see Renderer::new).
// ---------------------------------------------------------------------------
const VS_SHADOW: &str = r#"
attribute vec3 aPos;
uniform mediump mat4 uLightMvp;
void main() {
    gl_Position = uLightMvp * vec4(aPos, 1.0);
}
"#;

const FS_SHADOW: &str = r#"
precision mediump float;
uniform float uShadowFar;
void main() {
    // Window-space depth [0,1] linearised by the light's far plane.
    float d = gl_FragCoord.z / uShadowFar;
    gl_FragColor = vec4(d, d, d, 1.0);
}
"#;

/// Shadow map resolution. 256x256 keeps the fill-rate cost low on mobile GPUs
/// (Adreno 610-class) while still giving readable contact shadows.
pub const SHADOW_SIZE: i32 = 256;

const VS_2D: &str = r#"
attribute vec2 aPos;
attribute vec4 aCol;
uniform mat4 uOrtho;
varying mediump vec4 vCol;
void main() {
    gl_Position = uOrtho * vec4(aPos, 0.0, 1.0);
    vCol = aCol;
}
"#;

const FS_2D: &str = r#"
precision mediump float;
varying mediump vec4 vCol;
void main() {
    gl_FragColor = vCol;
}
"#;

#[derive(Clone, Copy)]
struct TexBatch {
    tex_id: u8,
    start: i32,
    count: i32,
}

pub struct Renderer {
    gl: Gl,
    prog_3d: GLuint,
    u_mvp: GLint,
    u_cam_pos: GLint,
    u_fog_density: GLint,
    u_unlit: GLint,
    u_use_tex: GLint,
    u_spec: GLint,
    u_post: GLint,
    u_desat: GLint,
    u_tex: GLint,
    u_norm_tex: GLint,
    u_roughness: GLint,
    u_metallic: GLint,
    u_lpos: [GLint; 4],
    u_lcol: [GLint; 4],
    u_lint: [GLint; 4],

    // Shadow mapping uniforms (prog_3d).
    u_shadow_mvp: GLint,
    u_shadow_tex: GLint,
    u_shadow_enable: GLint,
    u_viewmodel: GLint,
    u_fill: GLint,

    prog_2d: GLuint,
    u_ortho: GLint,

    // Shadow map pass.
    prog_shadow: GLuint,
    u_light_mvp: GLint,
    u_shadow_far: GLint,
    shadow_fbo: GLuint,
    shadow_tex: GLuint,
    shadow_size: i32,
    shadows_enabled: bool,

    albedo_tex: [GLuint; TEX_COUNT],
    normal_tex: [GLuint; TEX_COUNT],
    mipmaps_applied: bool,

    /// Optional real `.obj` soldier model; when `None` the procedural
    /// `push_soldier` geometry is used (no fake fallback — just the legacy mesh).
    soldier_model: Option<Model>,
    /// Optional real `.obj` viewmodels, one per WeaponKind index.
    viewmodel_models: [Option<Model>; 4],
    /// Optional real `.obj` environment props (sandbag wall, ammo crate, drum).
    prop_models: [Option<Model>; 3],
    /// Bundled PBR texture maps keyed by MTL filename -> (albedo, normal) GL IDs.
    model_textures: HashMap<String, (GLuint, GLuint)>,
    #[cfg(feature = "dev_diagnostics")]
    diag_assets_loaded: usize,
    #[cfg(feature = "dev_diagnostics")]
    diag_asset_errors: usize,

    vbo_static: GLuint,
    static_batches: Vec<TexBatch>,
    vbo_dyn: GLuint,
    dyn_batches: Vec<TexBatch>,
    cached_geo_ver: u32,
    vbo_scratch_3d: GLuint,
    vbo_scratch_2d: GLuint,

    verts_3d: Vec<Vert3D>,
    verts_2d: Vec<Vert2D>,
}

fn log_err(msg: &str) {
    crate::platform_android::log_msg(crate::platform_android::ANDROID_LOG_ERROR, msg);
}

fn log_info(msg: &str) {
    crate::platform_android::log_msg(crate::platform_android::ANDROID_LOG_INFO, msg);
}

unsafe fn gl_string(gl: &Gl, name: GLenum) -> String {
    match gl.glGetString {
        Some(f) => {
            let p = f(name);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
        None => String::new(),
    }
}

/// Last-resort frame used only if `Renderer::new` fails: clears the surface to
/// a visible dark slate colour (with the GL context already current) so the
/// app never sits on an indistinguishable black screen while retrying.
pub fn render_fallback_clear() {
    unsafe {
        if let Some(gl) = Gl::load() {
            (gl.glClearColor)(0.075, 0.105, 0.13, 1.0);
            (gl.glClear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        }
    }
}

impl Renderer {
    pub fn new(map: &Map, use_mipmaps: bool) -> Option<Self> {
        let gl = match Gl::load() {
            Some(g) => g,
            None => {
                log_err("Renderer: failed to resolve GLESv2 symbols via dlopen/dlsym");
                return None;
            }
        };
        unsafe {
            log_info(&format!(
                "GL context: version='{}' renderer='{}' vendor='{}'",
                gl_string(&gl, GL_VERSION),
                gl_string(&gl, GL_RENDERER),
                gl_string(&gl, GL_VENDOR)
            ));
            let prog_3d = compile_program(&gl, VS_3D, FS_3D, &[(0, "aPos"), (1, "aNorm"), (2, "aUv"), (3, "aCol")])?;
            let prog_2d = compile_program(&gl, VS_2D, FS_2D, &[(0, "aPos"), (1, "aCol")])?;

            let uloc = |p: GLuint, name: &str| {
                let c = CString::new(name).unwrap();
                (gl.glGetUniformLocation)(p, c.as_ptr())
            };

            let mut albedo_tex = [0u32; TEX_COUNT];
            let mut normal_tex = [0u32; TEX_COUNT];
            let pairs = generate_all();
            (gl.glGenTextures)(TEX_COUNT as GLsizei, albedo_tex.as_mut_ptr());
            (gl.glGenTextures)(TEX_COUNT as GLsizei, normal_tex.as_mut_ptr());

            let can_mip = use_mipmaps && gl.glGenerateMipmap.is_some();
            for i in 0..TEX_COUNT {
                upload_tex(&gl, albedo_tex[i], &pairs[i].albedo, can_mip);
                upload_tex(&gl, normal_tex[i], &pairs[i].normal, can_mip);
            }

            let mut vbos = [0u32; 4];
            (gl.glGenBuffers)(4, vbos.as_mut_ptr());

            let u_mvp = uloc(prog_3d, "uMvp");
            let u_cam_pos = uloc(prog_3d, "uCamPos");
            let u_fog_density = uloc(prog_3d, "uFogDensity");
            let u_unlit = uloc(prog_3d, "uUnlit");
            let u_use_tex = uloc(prog_3d, "uUseTex");
            let u_spec = uloc(prog_3d, "uSpecular");
            let u_roughness = uloc(prog_3d, "uRoughness");
            let u_metallic = uloc(prog_3d, "uMetallic");
            let u_post = uloc(prog_3d, "uPostGrade");
            let u_desat = uloc(prog_3d, "uDesaturate");
            let u_tex = uloc(prog_3d, "uTex");
            let u_norm_tex = uloc(prog_3d, "uNormTex");
            let u_lpos = [
                uloc(prog_3d, "uLPos0"),
                uloc(prog_3d, "uLPos1"),
                uloc(prog_3d, "uLPos2"),
                uloc(prog_3d, "uLPos3"),
            ];
            let u_lcol = [
                uloc(prog_3d, "uLCol0"),
                uloc(prog_3d, "uLCol1"),
                uloc(prog_3d, "uLCol2"),
                uloc(prog_3d, "uLCol3"),
            ];
            let u_lint = [
                uloc(prog_3d, "uLInt0"),
                uloc(prog_3d, "uLInt1"),
                uloc(prog_3d, "uLInt2"),
                uloc(prog_3d, "uLInt3"),
            ];
            // Shadow sampling uniforms on the main 3D program.
            let u_shadow_mvp = uloc(prog_3d, "uShadowMvp");
            let u_shadow_tex = uloc(prog_3d, "uShadowTex");
            let u_shadow_enable = uloc(prog_3d, "uShadowEnable");
            let u_viewmodel = uloc(prog_3d, "uViewModel");
            let u_fill = uloc(prog_3d, "uFill");
            let u_ortho = uloc(prog_2d, "uOrtho");

            let mut r = Self {
                gl,
                prog_3d,
                u_mvp,
                u_cam_pos,
                u_fog_density,
                u_unlit,
                u_use_tex,
                u_spec,
                u_roughness,
                u_metallic,
                u_post,
                u_desat,
                u_tex,
                u_norm_tex,
                u_lpos,
                u_lcol,
                u_lint,
                u_shadow_mvp,
                u_shadow_tex,
                u_shadow_enable,
                u_viewmodel,
                u_fill,
                prog_2d,
                u_ortho,
                // Shadow map pass state.
                prog_shadow: 0,
                u_light_mvp: 0,
                u_shadow_far: 0,
                shadow_fbo: 0,
                shadow_tex: 0,
                shadow_size: SHADOW_SIZE,
                shadows_enabled: false,
                albedo_tex,
                normal_tex,
                mipmaps_applied: can_mip,
                soldier_model: None,
                viewmodel_models: [None, None, None, None],
                prop_models: [None, None, None],
                model_textures: HashMap::new(),
                #[cfg(feature = "dev_diagnostics")]
                diag_assets_loaded: 0,
                #[cfg(feature = "dev_diagnostics")]
                diag_asset_errors: 0,
                vbo_static: vbos[0],
                static_batches: Vec::new(),
                vbo_dyn: vbos[1],
                dyn_batches: Vec::new(),
                cached_geo_ver: 0,
                vbo_scratch_3d: vbos[2],
                vbo_scratch_2d: vbos[3],
                verts_3d: Vec::with_capacity(8192),
                verts_2d: Vec::with_capacity(8192),
            };
            r.rebuild_static_map(map);
            r.rebuild_dynamic_map(map);

            // Load real .obj/.mtl models from assets/models/ (APK assets on
            // Android via AAssetManager). Missing slots keep procedural fallback.
            let models = crate::models::load_asset_models();
            #[cfg(feature = "dev_diagnostics")]
            let diag_model_count = [
                models.enemy_soldier.is_some(),
                models.m4a1_fp.is_some(),
                models.acr_fp.is_some(),
                models.m870_fp.is_some(),
                models.rpg_fp.is_some(),
                models.sandbag_wall.is_some(),
                models.ammo_crate.is_some(),
                models.oil_drum.is_some(),
            ]
            .iter()
            .filter(|&&ok| ok)
            .count();
            if let Some(m) = models.enemy_soldier {
                r.set_soldier_model(m);
            }
            if let Some(m) = models.m4a1_fp {
                r.set_viewmodel_model(0, m);
            }
            if let Some(m) = models.acr_fp {
                r.set_viewmodel_model(1, m);
            }
            if let Some(m) = models.m870_fp {
                r.set_viewmodel_model(2, m);
            }
            if let Some(m) = models.rpg_fp {
                r.set_viewmodel_model(3, m);
            }
            r.prop_models = [models.sandbag_wall, models.ammo_crate, models.oil_drum];

            // Upload bundled albedo + normal PNG textures for model materials.
            for tex in &models.textures {
                let mut id = 0u32;
                (gl.glGenTextures)(1, &mut id);
                upload_rgba_tex(&gl, id, &tex.rgba, tex.width, tex.height, can_mip);
                if tex.name.contains("normal") {
                    let key = tex.name.replace("_normal.png", "_albedo.png");
                    r.model_textures.entry(key).or_insert((0, 0)).1 = id;
                } else {
                    r.model_textures.entry(tex.name.clone()).or_insert((0, 0)).0 = id;
                }
            }
            log_info(&format!("Loaded {} bundled model textures", r.model_textures.len()));
            #[cfg(feature = "dev_diagnostics")]
            {
                r.diag_assets_loaded = diag_model_count + models.textures.len();
                r.diag_asset_errors = 14 - r.diag_assets_loaded;
            }

            // ----- Directional shadow map (optional, gracefully disabled) -----
            let mut shadows_enabled = false;
            let mut prog_shadow = 0u32;
            let mut shadow_fbo = 0u32;
            let mut shadow_tex = 0u32;
            // All FBO symbols are guaranteed present if Gl::load() succeeded.
            if let Some(ps) = compile_program(&gl, VS_SHADOW, FS_SHADOW, &[(0, "aPos")]) {
                prog_shadow = ps;
                // Colour-encoded depth texture (ES 2.0 compatible).
                (gl.glGenTextures)(1, &mut shadow_tex);
                (gl.glBindTexture)(GL_TEXTURE_2D, shadow_tex);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
                (gl.glTexImage2D)(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as GLint,
                    SHADOW_SIZE,
                    SHADOW_SIZE,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    ptr::null(),
                );
                (gl.glGenFramebuffers)(1, &mut shadow_fbo);
                (gl.glBindFramebuffer)(GL_FRAMEBUFFER, shadow_fbo);
                (gl.glFramebufferTexture2D)(
                    GL_FRAMEBUFFER,
                    GL_COLOR_ATTACHMENT0,
                    GL_TEXTURE_2D,
                    shadow_tex,
                    0,
                );
                let status = (gl.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
                if status == GL_FRAMEBUFFER_COMPLETE {
                    shadows_enabled = true;
                    log_info("Shadow map initialised");
                } else {
                    log_err(&format!(
                        "Shadow map FBO incomplete (status=0x{:x})",
                        status
                    ));
                    (gl.glDeleteFramebuffers)(1, &shadow_fbo);
                    shadow_fbo = 0;
                    (gl.glDeleteTextures)(1, &shadow_tex);
                    shadow_tex = 0;
                }
                (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
            }

            r.prog_shadow = prog_shadow;
            r.u_light_mvp = uloc(prog_shadow, "uLightMvp");
            r.u_shadow_far = uloc(prog_shadow, "uShadowFar");
            r.shadow_fbo = shadow_fbo;
            r.shadow_tex = shadow_tex;
            r.shadows_enabled = shadows_enabled;

            Some(r)
        }
    }

    /// Inject a real loaded `.obj` soldier model. When `None` the procedural
    /// `push_soldier` geometry is used instead (legacy fallback, not a cube).
    pub fn set_soldier_model(&mut self, model: Model) {
        self.soldier_model = Some(model);
    }

    /// Inject a real loaded `.obj` viewmodel for a `WeaponKind` index.
    pub fn set_viewmodel_model(&mut self, idx: usize, model: Model) {
        if idx < self.viewmodel_models.len() {
            self.viewmodel_models[idx] = Some(model);
        }
    }

    fn rebuild_static_map(&mut self, map: &Map) {
        let mut by_tex: [Vec<Vert3D>; TEX_COUNT] = Default::default();
        // Ground plane covering full 4-zone campaign corridor (tex 5 = Ground)
        push_quad_up(
            &mut by_tex[5],
            Vec3::new(-MAP_HALF_X - 10.0, 0.0, MAP_MIN_Z - 10.0),
            Vec3::new(MAP_HALF_X + 10.0, 0.0, MAP_MAX_Z + 10.0),
            0.22,
            [0.92, 0.90, 0.86, 1.0],
        );
        for b in &map.blocks {
            if b.is_dynamic() {
                continue;
            }
            let tid = (b.mat.tex_id() as usize).min(TEX_COUNT - 1);
            push_aabb_textured(&mut by_tex[tid], b.bounds, b.uv_scale, [b.tint[0], b.tint[1], b.tint[2], 1.0]);
        }

        self.verts_3d.clear();
        self.static_batches.clear();
        for (tid, mut list) in by_tex.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let start = self.verts_3d.len() as i32;
            let count = list.len() as i32;
            self.verts_3d.append(&mut list);
            self.static_batches.push(TexBatch {
                tex_id: tid as u8,
                start,
                count,
            });
        }
        unsafe {
            (self.gl.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo_static);
            (self.gl.glBufferData)(
                GL_ARRAY_BUFFER,
                (self.verts_3d.len() * std::mem::size_of::<Vert3D>()) as GLsizeiptr,
                self.verts_3d.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );
        }
    }

    fn rebuild_dynamic_map(&mut self, map: &Map) {
        let mut by_tex: [Vec<Vert3D>; TEX_COUNT] = Default::default();
        for b in &map.blocks {
            if !b.is_dynamic() || !b.alive {
                continue;
            }
            let dmg = clamp(b.hp / b.max_hp, 0.0, 1.0);
            let dark = 0.62 + 0.38 * dmg;
            let tid = (b.mat.tex_id() as usize).min(TEX_COUNT - 1);
            push_aabb_textured(&mut by_tex[tid], b.bounds, b.uv_scale, [b.tint[0] * dark, b.tint[1] * dark, b.tint[2] * dark, 1.0]);
        }
        self.verts_3d.clear();
        self.dyn_batches.clear();
        for (tid, mut list) in by_tex.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let start = self.verts_3d.len() as i32;
            let count = list.len() as i32;
            self.verts_3d.append(&mut list);
            self.dyn_batches.push(TexBatch {
                tex_id: tid as u8,
                start,
                count,
            });
        }
        unsafe {
            (self.gl.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo_dyn);
            (self.gl.glBufferData)(
                GL_ARRAY_BUFFER,
                (self.verts_3d.len() * std::mem::size_of::<Vert3D>()) as GLsizeiptr,
                if self.verts_3d.is_empty() { ptr::null() } else { self.verts_3d.as_ptr() as *const c_void },
                GL_DYNAMIC_DRAW,
            );
        }
        self.cached_geo_ver = map.geometry_version;
    }

    pub fn render(&mut self, game: &Game, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        if self.cached_geo_ver != game.map.geometry_version {
            self.rebuild_dynamic_map(&game.map);
        }

        let wf = width as f32;
        let hf = height as f32;
        let aspect = wf / hf;
        let gp = game.settings.graphics.params();
        let high_detail = game.settings.graphics != GraphicsPreset::Low;

        unsafe {
            let gl = self.gl; // Copy of the function-pointer table, avoids borrowing `self`
            let mu = ModelUniforms {
                use_tex: self.u_use_tex,
                roughness: self.u_roughness,
                metallic: self.u_metallic,
                tex: self.u_tex,
                norm_tex: self.u_norm_tex,
                fill: self.u_fill,
            };
            (gl.glViewport)(0, 0, width, height);
            (gl.glClearColor)(0.46, 0.50, 0.52, 1.0);
            (gl.glClear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);

            // 1. Overcast military sky dome gradient
            (gl.glDisable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glDisable)(GL_BLEND);
            (gl.glUseProgram)(self.prog_2d);
            let ortho = Mat4::ortho_2d(wf, hf);
            (gl.glUniformMatrix4fv)(self.u_ortho, 1, 0, ortho.0.as_ptr());

            self.verts_2d.clear();
            let horizon_y = hf * (0.52 + clamp(game.pitch * 0.45, -0.35, 0.35));
            push_grad_rect_2d(&mut self.verts_2d, 0.0, 0.0, wf, horizon_y.max(1.0), [0.22, 0.28, 0.34, 1.0], [0.60, 0.62, 0.60, 1.0]);
            push_grad_rect_2d(&mut self.verts_2d, 0.0, horizon_y, wf, hf - horizon_y + 10.0, [0.52, 0.54, 0.52, 1.0], [0.30, 0.31, 0.29, 1.0]);
            self.flush_2d();

            // 2. 3D World Pass
            let (cam_eye, cam_target) = game.camera_transform();
            let cam_fwd = (cam_target - cam_eye).normalize_or_zero();
            let fov = game.current_fov_deg().to_radians();
            let proj = Mat4::perspective(fov, aspect, 0.10, gp.draw_distance);
            let roll = Mat4::rotate_z(game.camera_roll());
            let view = roll.mul(Mat4::look_at(cam_eye, cam_target, Vec3::UP));
            let vp = proj.mul(view);

            // -----------------------------------------------------------------
            // 1b. Directional shadow map pass (renders static map geometry from
            // the sun's POV into a colour-encoded depth texture). Gracefully
            // skipped if shadows were not initialised.
            // -----------------------------------------------------------------
            let light_vp: Option<Mat4> = if self.shadows_enabled && gp.shadow_quality > 0 {
                let sun_dir = Vec3::new(0.38, 0.82, 0.42).normalize_or_zero();
                let focus = cam_eye + cam_fwd * (gp.draw_distance * 0.5);
                let light_eye = focus - sun_dir * gp.draw_distance;
                let light_view = Mat4::look_at(light_eye, focus, Vec3::UP);
                let range = gp.draw_distance * 0.5;
                let light_proj =
                    Mat4::ortho(-range, range, -range, range, 0.1, gp.draw_distance * 2.0);
                let lvp = light_proj.mul(light_view);

                let gl = self.gl;
                (gl.glBindFramebuffer)(GL_FRAMEBUFFER, self.shadow_fbo);
                (gl.glViewport)(0, 0, self.shadow_size, self.shadow_size);
                (gl.glClearColor)(1.0, 1.0, 1.0, 1.0);
                (gl.glClear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
                (gl.glDisable)(GL_BLEND);
                (gl.glEnable)(GL_DEPTH_TEST);
                (gl.glEnable)(GL_CULL_FACE);
                (gl.glCullFace)(GL_BACK);
                (gl.glUseProgram)(self.prog_shadow);
                (gl.glUniformMatrix4fv)(
                    self.u_light_mvp,
                    1,
                    0,
                    lvp.0.as_ptr(),
                );
                (gl.glUniform1f)(self.u_shadow_far, gp.draw_distance * 2.0);

                bind_vert3d_layout(&gl, self.vbo_static);
                for b in &self.static_batches {
                    (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
                }
                bind_vert3d_layout(&gl, self.vbo_dyn);
                for b in &self.dyn_batches {
                    (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
                }

                // Loaded .obj soldiers and props cast directional shadows too.
                bind_vert3d_layout(&gl, self.vbo_scratch_3d);
                if let Some(ref model) = self.soldier_model {
                    for bot in &game.bots {
                        if in_view(cam_eye, cam_fwd, bot.pos, gp.draw_distance, 0.30) {
                            let mat = bot_model_transform(bot, game.real_time);
                            draw_model_shadow(&gl, &mut self.verts_3d, self.vbo_scratch_3d, model, &mat);
                        }
                    }
                }
                for prop in &game.map.props {
                    let (model_opt, scale) = match prop.kind {
                        crate::map::PropKind::SandbagWall => (self.prop_models[0].as_ref(), 1.32),
                        crate::map::PropKind::OilDrumRed | crate::map::PropKind::OilDrumOlive => {
                            (self.prop_models[2].as_ref(), 1.12)
                        }
                        _ => (None, 1.0),
                    };
                    if let Some(model) = model_opt {
                        if in_view(cam_eye, cam_fwd, prop.pos, gp.draw_distance, 0.25) {
                            let mat = Mat4::translation(prop.pos)
                                .mul(Mat4::rotate_y(prop.yaw))
                                .mul(Mat4::scale(Vec3::new(prop.scale, prop.scale * scale, prop.scale)));
                            draw_model_shadow(&gl, &mut self.verts_3d, self.vbo_scratch_3d, model, &mat);
                        }
                    }
                }

                (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
                (gl.glViewport)(0, 0, width, height);
                Some(lvp)
            } else {
                None
            };

            (gl.glEnable)(GL_DEPTH_TEST);
            (gl.glEnable)(GL_CULL_FACE);
            (gl.glCullFace)(GL_BACK);
            (gl.glUseProgram)(self.prog_3d);
            (gl.glUniformMatrix4fv)(self.u_mvp, 1, 0, vp.0.as_ptr());
            (gl.glUniform3f)(self.u_cam_pos, cam_eye.x, cam_eye.y, cam_eye.z);
            (gl.glUniform1f)(self.u_fog_density, gp.fog_density);
            (gl.glUniform1f)(self.u_unlit, 0.0);
            (gl.glUniform1f)(self.u_use_tex, 1.0);
            (gl.glUniform1f)(self.u_spec, if gp.specular_enabled { 1.0 } else { 0.0 });
            (gl.glUniform1f)(self.u_post, if gp.post_processing { 1.0 } else { 0.0 });
            let desat = if game.mission.time_scale < 0.9 { 0.48 } else { 0.0 };
            (gl.glUniform1f)(self.u_desat, desat);
            (gl.glUniform1i)(self.u_tex, 0);
            (gl.glUniform1i)(self.u_norm_tex, 1);

            // Shadow sampling uniforms for the main pass.
            let shadow_active = light_vp.is_some();
            (gl.glUniform1f)(self.u_shadow_enable, if shadow_active { 1.0 } else { 0.0 });
            if shadow_active {
                if let Some(ref lvp) = light_vp {
                    (gl.glUniformMatrix4fv)(self.u_shadow_mvp, 1, 0, lvp.0.as_ptr());
                    (gl.glUniform1i)(self.u_shadow_tex, 2);
                    (gl.glActiveTexture)(GL_TEXTURE2);
                    (gl.glBindTexture)(GL_TEXTURE_2D, self.shadow_tex);
                    (gl.glActiveTexture)(GL_TEXTURE0);
                }
            }

            let lights = pick_four_lights(game, gp.max_dynamic_lights);
            for i in 0..4 {
                (gl.glUniform3f)(self.u_lpos[i], lights[i].0.x, lights[i].0.y, lights[i].0.z);
                (gl.glUniform3f)(self.u_lcol[i], lights[i].1[0], lights[i].1[1], lights[i].1[2]);
                (gl.glUniform1f)(self.u_lint[i], lights[i].2);
            }

            bind_vert3d_layout(&gl, self.vbo_static);
            for b in &self.static_batches {
                let tid = b.tex_id as usize;
                (gl.glActiveTexture)(GL_TEXTURE0);
                (gl.glBindTexture)(GL_TEXTURE_2D, self.albedo_tex[tid]);
                (gl.glActiveTexture)(GL_TEXTURE1);
                (gl.glBindTexture)(GL_TEXTURE_2D, self.normal_tex[tid]);
                (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
            }
            bind_vert3d_layout(&gl, self.vbo_dyn);
            for b in &self.dyn_batches {
                let tid = b.tex_id as usize;
                (gl.glActiveTexture)(GL_TEXTURE0);
                (gl.glBindTexture)(GL_TEXTURE_2D, self.albedo_tex[tid]);
                (gl.glActiveTexture)(GL_TEXTURE1);
                (gl.glBindTexture)(GL_TEXTURE_2D, self.normal_tex[tid]);
                (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
            }

            // 3. Detailed Dynamic 3D Meshes (Props, Human Soldiers, Rockets, Grenades) with Frustum Culling
            (gl.glUniform1f)(self.u_use_tex, 0.0);
            self.verts_3d.clear();
            for prop in &game.map.props {
                // Loaded .obj props are drawn with their own materials below.
                let has_model = match prop.kind {
                    crate::map::PropKind::SandbagWall => self.prop_models[0].is_some(),
                    crate::map::PropKind::OilDrumRed | crate::map::PropKind::OilDrumOlive => {
                        self.prop_models[2].is_some()
                    }
                    crate::map::PropKind::AmmoCrate => self.prop_models[1].is_some(),
                    _ => false,
                };
                if !has_model && in_view(cam_eye, cam_fwd, prop.pos, gp.draw_distance, 0.25) {
                    push_prop(&mut self.verts_3d, prop, game.real_time);
                }
            }
            if self.soldier_model.is_none() {
                for bot in &game.bots {
                    if in_view(cam_eye, cam_fwd, bot.pos, gp.draw_distance, 0.30) {
                        push_soldier(&mut self.verts_3d, bot, high_detail);
                    }
                }
            }
            for p in &game.projectiles {
                match p.kind {
                    ProjectileKind::Rocket => {
                        let d = p.vel.normalize_or_zero();
                        let mat = Mat4::translation(p.pos).mul(Mat4::rotate_y((-d.x).atan2(-d.z)));
                        push_box_xform(&mut self.verts_3d, mat, Vec3::ZERO, Vec3::new(0.11, 0.11, 0.52), [0.34, 0.36, 0.28, 1.0]);
                        push_box_xform(&mut self.verts_3d, mat, Vec3::new(0.0, 0.0, -0.30), Vec3::new(0.14, 0.14, 0.18), [0.95, 0.62, 0.18, 1.0]);
                    }
                    ProjectileKind::Frag | ProjectileKind::Smoke => {
                        let col = if p.kind == ProjectileKind::Smoke {
                            [0.44, 0.48, 0.46, 1.0]
                        } else {
                            [0.30, 0.40, 0.26, 1.0]
                        };
                        let mat = Mat4::translation(p.pos)
                            .mul(Mat4::rotate_x(game.real_time * 9.0))
                            .mul(Mat4::rotate_z(game.real_time * 7.0));
                        push_box_xform(&mut self.verts_3d, mat, Vec3::ZERO, Vec3::new(0.14, 0.20, 0.14), col);
                    }
                    ProjectileKind::Bullet => {}
                }
            }
            self.flush_3d();

            // 3b. Real .obj soldier models (per-material PBR + bundled textures)
            if let Some(ref model) = self.soldier_model {
                for bot in &game.bots {
                    if in_view(cam_eye, cam_fwd, bot.pos, gp.draw_distance, 0.30) {
                        let mat = bot_model_transform(bot, game.real_time);
                        draw_model_materials(
                            &gl, &mut self.verts_3d, self.vbo_scratch_3d, model, &mat,
                            &mu, &self.model_textures, ENEMY_ALBEDO_GAIN, ENEMY_FILL,
                        );
                    }
                }
            }

            // 3c. Real .obj environment props (sandbags, drums, crates)
            for prop in &game.map.props {
                let (model_opt, scale) = match prop.kind {
                    crate::map::PropKind::SandbagWall => (self.prop_models[0].as_ref(), 1.32),
                    crate::map::PropKind::OilDrumRed | crate::map::PropKind::OilDrumOlive => {
                        (self.prop_models[2].as_ref(), 1.12)
                    }
                    crate::map::PropKind::AmmoCrate => (self.prop_models[1].as_ref(), 1.0),
                    _ => (None, 1.0),
                };
                if let Some(model) = model_opt {
                    if in_view(cam_eye, cam_fwd, prop.pos, gp.draw_distance, 0.25) {
                        let mat = Mat4::translation(prop.pos)
                            .mul(Mat4::rotate_y(prop.yaw))
                            .mul(Mat4::scale(Vec3::new(prop.scale, prop.scale * scale, prop.scale)));
                        draw_model_materials(
                            &gl, &mut self.verts_3d, self.vbo_scratch_3d, model, &mat,
                            &mu, &self.model_textures, 1.0, 0.0,
                        );
                    }
                }
            }

            // 4. Unlit Alpha FX: Grounded shadows, Bullet holes, Tracers, Particles, Muzzle flashes
            (gl.glEnable)(GL_BLEND);
            (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            (gl.glDepthMask)(0);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glUniform1f)(self.u_unlit, 1.0);
            self.verts_3d.clear();

            // Contact shadows under living soldiers
            for bot in &game.bots {
                if bot.alive && in_view(cam_eye, cam_fwd, bot.pos, gp.draw_distance, 0.35) {
                    push_quad_up(
                        &mut self.verts_3d,
                        Vec3::new(bot.pos.x - 0.42, 0.02, bot.pos.z - 0.42),
                        Vec3::new(bot.pos.x + 0.42, 0.02, bot.pos.z + 0.42),
                        1.0,
                        [0.04, 0.04, 0.04, 0.38],
                    );
                }
            }
            // Persistent bullet decals
            for d in &game.decals {
                if in_view(cam_eye, cam_fwd, d.pos, gp.draw_distance * 0.65, 0.3) {
                    let a = clamp(d.life / 4.0, 0.0, 0.72);
                    push_decal(&mut self.verts_3d, d.pos, d.normal, d.size, [0.06, 0.06, 0.05, a]);
                }
            }
            for tr in &game.tracers {
                let a = (tr.life / tr.max_life).clamp(0.0, 1.0);
                push_tracer(&mut self.verts_3d, tr.start, tr.end, 0.026, [tr.color[0], tr.color[1], tr.color[2], a * 0.90]);
            }
            for bot in &game.bots {
                if bot.alive && bot.muzzle_flash > 0.0 {
                    let fwd = yaw_pitch_forward(bot.yaw, bot.pitch);
                    let mp = bot.eye_pos() + fwd * 0.72 + Vec3::new(0.0, -0.14, 0.0);
                    let s = 0.22 + bot.muzzle_flash * 1.5;
                    push_box_simple(&mut self.verts_3d, mp, Vec3::new(s, s, s), [1.0, 0.85, 0.32, 0.92]);
                }
            }
            for p in &game.particles {
                let a = (p.life / p.max_life).clamp(0.0, 1.0) * p.color[3];
                push_box_simple(&mut self.verts_3d, p.pos, Vec3::new(p.size, p.size, p.size), [p.color[0], p.color[1], p.color[2], a]);
            }
            self.flush_3d();
            (gl.glDepthMask)(1);
            (gl.glDisable)(GL_BLEND);

            // 5. First-Person Viewmodel (cleared depth buffer -> zero wall clipping)
            if matches!(game.screen, Screen::Playing | Screen::Paused) {
                (gl.glClear)(GL_DEPTH_BUFFER_BIT);
                (gl.glEnable)(GL_DEPTH_TEST);
                (gl.glEnable)(GL_CULL_FACE);
                (gl.glUniform1f)(self.u_unlit, 0.0);
                (gl.glUniform1f)(self.u_use_tex, 0.0);
                (gl.glUniform1f)(self.u_viewmodel, 1.0);
                let vm_proj = Mat4::perspective(60.0f32.to_radians(), aspect, 0.05, 10.0);
                (gl.glUniformMatrix4fv)(self.u_mvp, 1, 0, vm_proj.0.as_ptr());
                (gl.glUniform3f)(self.u_cam_pos, 0.0, 0.0, 0.0);
                (gl.glUniform1f)(self.u_fog_density, 0.0);

                let weapon_idx = crate::ballistics::Loadout::idx(game.loadout.active);
                let vm_model = self.viewmodel_models[weapon_idx].as_ref();
                let has_vm_model = vm_model.is_some();
                let (vm_x, vm_y, vm_z) = viewmodel_rest_pos(game.loadout.active, game.ads_blend);
                if let Some(model) = vm_model {
                    // Replicate the viewmodel bob/ADS/recoil transform from
                    // geometry::push_viewmodel so the real model sits in the
                    // same screen space as the procedural one.
                    let ads = game.ads_blend;
                    let bob = game.weapon_bob;
                    let is_reloading = game.loadout.is_reloading();
                    let rp = game.loadout.reload_progress();
                    let st = game.loadout.switch_timer;
                    let bob_x = bob.cos() * 0.011 * (1.0 - ads * 0.86);
                    let bob_y = (bob * 2.0).sin().abs() * 0.013 * (1.0 - ads * 0.86);
                    let rel_sin = if is_reloading {
                        (rp * std::f32::consts::PI).sin()
                    } else {
                        0.0
                    };
                    let sw_drop = (st / 0.24).clamp(0.0, 1.0) * 0.26;
                    let kick_z = game.recoil_kick * 0.13;
                    let kick_p = game.recoil_kick * 0.28;
                    // Hip-fire offset (right/down) blended to ADS pose.
                    let (base_x, base_y, base_z) = (vm_x, vm_y, vm_z);
                    let pos = Vec3::new(
                        base_x + bob_x - game.sprint_blend * 0.08 + game.lean_blend * 0.03,
                        base_y - bob_y - rel_sin * 0.12 - sw_drop - game.sprint_blend * 0.04,
                        base_z + kick_z,
                    );
                    let mat = Mat4::translation(pos)
                        .mul(Mat4::rotate_y(game.sprint_blend * 0.42))
                        .mul(Mat4::rotate_x(kick_p - rel_sin * 0.38 - game.sprint_blend * 0.18))
                        .mul(Mat4::rotate_z(rel_sin * 0.28 - game.lean_blend * 0.14 + game.sprint_blend * 0.22))
                        .mul(Mat4::scale(Vec3::new(VIEWMODEL_SCALE, VIEWMODEL_SCALE, VIEWMODEL_SCALE)));
                    draw_model_materials(
                        &gl, &mut self.verts_3d, self.vbo_scratch_3d, model, &mat,
                        &mu, &self.model_textures, VIEWMODEL_ALBEDO_GAIN, VIEWMODEL_FILL,
                    );
                } else {
                    self.verts_3d.clear();
                    push_viewmodel(
                        &mut self.verts_3d,
                        game.loadout.active,
                        game.ads_blend,
                        game.weapon_bob,
                        game.recoil_kick,
                        game.loadout.reload_progress(),
                        game.loadout.is_reloading(),
                        game.pump_anim,
                        game.loadout.switch_timer,
                        game.sprint_blend,
                        game.lean_blend,
                        game.loadout.current().mag,
                    );
                    self.flush_3d();
                }

                if game.player_muzzle_flash > 0.0 {
                    (gl.glEnable)(GL_BLEND);
                    (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
                    (gl.glUniform1f)(self.u_unlit, 1.0);
                    self.verts_3d.clear();
                    // Real model: flash sits at the muzzle of the shifted gun.
                    let (mx, my, mz) = if has_vm_model {
                        (vm_x, vm_y + 0.01, vm_z - 0.84 * VIEWMODEL_SCALE)
                    } else {
                        (lerp(0.22, 0.0, game.ads_blend), lerp(-0.18, -0.09, game.ads_blend), -0.82)
                    };
                    let s = 0.14 + game.player_muzzle_flash * 2.2;
                    push_box_simple(&mut self.verts_3d, Vec3::new(mx, my, mz), Vec3::new(s, s * 0.7, 0.08), [1.0, 0.88, 0.36, 0.95]);
                    self.flush_3d();
                    (gl.glDisable)(GL_BLEND);
                }
                (gl.glUniform1f)(self.u_viewmodel, 0.0);
            }

            // 6. 2D Tactical Glass HUD & Screens
            (gl.glDisable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glEnable)(GL_BLEND);
            (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            (gl.glUseProgram)(self.prog_2d);
            (gl.glUniformMatrix4fv)(self.u_ortho, 1, 0, ortho.0.as_ptr());

            let hrects = HudRects::compute(wf, hf, &game.hud_cfg);
            let mrects = MenuRects::compute(wf, hf);
            self.verts_2d.clear();
            match game.screen {
                Screen::Playing => self.draw_hud(game, &hrects, &vp, cam_eye),
                Screen::Start => self.draw_start_screen(game, &mrects),
                Screen::MissionSelect => self.draw_mission_select(game, &mrects),
                Screen::Loadout => self.draw_loadout_screen(game, &mrects),
                Screen::Settings => self.draw_settings_screen(game, &mrects),
                Screen::HudEditor => self.draw_hud_editor(game, &hrects, &mrects),
                Screen::Paused => {
                    self.draw_hud(game, &hrects, &vp, cam_eye);
                    self.draw_pause_screen(&mrects);
                }
                Screen::MissionComplete => self.draw_mission_complete(game, &mrects),
                Screen::GameOver => self.draw_game_over(game, &mrects),
                Screen::Credits => self.draw_credits_screen(&mrects),
            }
            self.flush_2d();
        }
    }

    unsafe fn flush_3d(&self) {
        if self.verts_3d.is_empty() {
            return;
        }
        let gl = &self.gl;
        (gl.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo_scratch_3d);
        (gl.glBufferData)(
            GL_ARRAY_BUFFER,
            (self.verts_3d.len() * std::mem::size_of::<Vert3D>()) as GLsizeiptr,
            self.verts_3d.as_ptr() as *const c_void,
            GL_DYNAMIC_DRAW,
        );
        bind_vert3d_layout(gl, self.vbo_scratch_3d);
        (gl.glDrawArrays)(GL_TRIANGLES, 0, self.verts_3d.len() as GLsizei);
    }

    unsafe fn flush_2d(&self) {
        if self.verts_2d.is_empty() {
            return;
        }
        let gl = &self.gl;
        (gl.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo_scratch_2d);
        (gl.glBufferData)(
            GL_ARRAY_BUFFER,
            (self.verts_2d.len() * std::mem::size_of::<Vert2D>()) as GLsizeiptr,
            self.verts_2d.as_ptr() as *const c_void,
            GL_DYNAMIC_DRAW,
        );
        let stride = std::mem::size_of::<Vert2D>() as GLsizei;
        (gl.glEnableVertexAttribArray)(0);
        (gl.glEnableVertexAttribArray)(1);
        (gl.glDisableVertexAttribArray)(2);
        (gl.glDisableVertexAttribArray)(3);
        (gl.glVertexAttribPointer)(0, 2, GL_FLOAT, 0, stride, 0 as *const c_void);
        (gl.glVertexAttribPointer)(1, 4, GL_FLOAT, 0, stride, 8 as *const c_void);
        (gl.glDrawArrays)(GL_TRIANGLES, 0, self.verts_2d.len() as GLsizei);
    }

    // -----------------------------------------------------------------------
    // In-Game Tactical Glass HUD
    // -----------------------------------------------------------------------
    fn draw_hud(&mut self, game: &Game, r: &HudRects, vp: &Mat4, cam_eye: Vec3) {
        let u = r.unit;
        let ts = (u * 0.038).clamp(1.9, 3.4);
        let cx = r.w * 0.5;
        let cy = r.h * 0.5;

        // 1. Low-health / hit red vignette (non-graphic)
        let low_hp = clamp((42.0 - game.hp) / 42.0, 0.0, 1.0) * (0.5 + 0.25 * (game.real_time * 6.0).sin());
        let vig = clamp(game.damage_vignette * 0.68 + low_hp * 0.44, 0.0, 0.78);
        if vig > 0.01 {
            let edge = r.h * 0.22;
            let c_in = [0.75, 0.06, 0.05, 0.0];
            let c_out = [0.75, 0.06, 0.05, vig];
            push_grad_rect_2d(&mut self.verts_2d, 0.0, 0.0, r.w, edge, c_out, c_in);
            push_grad_rect_2d(&mut self.verts_2d, 0.0, r.h - edge, r.w, edge, c_in, c_out);
            let side = r.w * 0.16;
            push_grad_rect_h_2d(&mut self.verts_2d, 0.0, 0.0, side, r.h, c_out, c_in);
            push_grad_rect_h_2d(&mut self.verts_2d, r.w - side, 0.0, side, r.h, c_in, c_out);
        }

        // 2. Slow-mo breach border flash
        if game.mission.time_scale < 0.9 {
            push_rect_outline(&mut self.verts_2d, Rect::new(0.0, 0.0, r.w, r.h), 8.0, [0.35, 0.78, 1.0, 0.45]);
        }

        // 3. Damage direction indicator around center
        if game.damage_dir_timer > 0.0 {
            let a = (game.damage_dir_timer / 1.25).clamp(0.0, 1.0);
            let dist = u * 1.4;
            let dx = game.damage_dir_angle.sin();
            let dy = -game.damage_dir_angle.cos();
            let px = cx + dx * dist;
            let py = cy + dy * dist;
            push_disc_2d(&mut self.verts_2d, px, py, 10.0, 8, [0.98, 0.18, 0.14, a * 0.88]);
        }

        // 4. World-space Floating Diamond Objective Waypoint
        if let Some((wp_pos, wp_tag)) = game.mission.current_waypoint() {
            let dist_m = wp_pos.xz_dist(game.player_pos).round() as i32;
            if let Some((sx, sy)) = project_to_screen(vp, wp_pos + Vec3::new(0.0, 1.2, 0.0), r.w, r.h) {
                let bx = clamp(sx, u * 0.9, r.w - u * 0.9);
                let by = clamp(sy, u * 1.2, r.h - u * 1.4);
                push_diamond(&mut self.verts_2d, bx, by, 13.0, [0.98, 0.78, 0.22, 0.95]);
                push_diamond(&mut self.verts_2d, bx, by, 7.0, [0.10, 0.12, 0.12, 0.90]);
                push_text_centered(&mut self.verts_2d, &format!("{} {}M", wp_tag, dist_m), bx, by + 16.0, ts * 0.65, [0.98, 0.90, 0.56, 0.96]);
            }
        }

        // 5. Dynamic Hip Crosshair + Per-Weapon ADS Sights + Hitmarker + Reload Bar
        let ads_t = clamp(game.ads_blend, 0.0, 1.0);
        // Global ADS rule: the default 4-line hip crosshair fades completely
        // out before the sight picture settles, so it never overlaps any optic.
        let hip_alpha = clamp(1.0 - ads_t * 2.5, 0.0, 1.0);
        if hip_alpha > 0.01 {
            let spread_px = match game.loadout.active {
                WeaponKind::M4a1 | WeaponKind::Acr => lerp(14.0, 3.0, game.ads_blend) + game.recoil_kick * 36.0 + game.move_spread * 10.0 * (1.0 - game.ads_blend),
                WeaponKind::Shotgun => lerp(28.0, 14.0, game.ads_blend) + game.recoil_kick * 38.0,
                WeaponKind::Rpg => lerp(20.0, 8.0, game.ads_blend),
            };
            let tick_len = 8.5;
            let thick = 2.2;
            let ch_col = [0.92, 0.96, 0.88, 0.86 * hip_alpha];
            push_rect(&mut self.verts_2d, cx - spread_px - tick_len, cy - thick * 0.5, tick_len, thick, ch_col);
            push_rect(&mut self.verts_2d, cx + spread_px, cy - thick * 0.5, tick_len, thick, ch_col);
            push_rect(&mut self.verts_2d, cx - thick * 0.5, cy - spread_px - tick_len, thick, tick_len, ch_col);
            push_rect(&mut self.verts_2d, cx - thick * 0.5, cy + spread_px, thick, tick_len, ch_col);
        }
        if ads_t > 0.35 {
            let a = clamp((ads_t - 0.35) / 0.25, 0.0, 1.0);
            match game.loadout.active {
                WeaponKind::M4a1 => {
                    // M4A1 holographic sight: only the crisp red dot inside the
                    // 3D optic frame (no white crosshair behind or around it).
                    let dot_r = (u * 0.028).clamp(1.6, 3.2);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r * 2.5, 12, [1.0, 0.20, 0.14, 0.16 * a]);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r, 12, [1.0, 0.20, 0.14, 0.98 * a]);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r * 0.42, 10, [1.0, 0.86, 0.78, 0.96 * a]);
                }
                WeaponKind::Acr => {
                    // ACR 6.8 clean circular aperture (PUBG-style): dark ring
                    // sized to the projected 3D optic hood so it sits inside
                    // the frame like a diopter insert, lower front post with
                    // its tip on the aim point, and a centre red dot.
                    let sight_r = (r.h * 0.030).clamp(16.0, 64.0);
                    let ring_t = (r.h * 0.0042).clamp(1.6, 6.0);
                    push_ring_2d(&mut self.verts_2d, cx, cy, sight_r, ring_t, 28, [0.045, 0.052, 0.055, 0.94 * a]);
                    push_ring_2d(&mut self.verts_2d, cx, cy, sight_r - ring_t * 0.48, (ring_t * 0.22).max(1.0), 28, [0.62, 0.68, 0.62, 0.48 * a]);
                    let post_w = (ring_t * 0.62).max(2.0);
                    push_rect(&mut self.verts_2d, cx - post_w * 0.5, cy, post_w, sight_r * 0.78, [0.035, 0.042, 0.045, 0.96 * a]);
                    let dot_r = (r.h * 0.0021).clamp(1.5, 3.0);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r * 1.9, 12, [1.0, 0.22, 0.16, 0.26 * a]);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r, 12, [1.0, 0.20, 0.14, 0.98 * a]);
                }
                WeaponKind::Shotgun => {
                    // M870 keeps its existing viewmodel alignment: the physical
                    // brass bead on the barrel is the only ADS reference and
                    // nothing else is drawn (no default crosshair, no dot).
                }
                WeaponKind::Rpg => {
                    // RPG-7: the U-notch cutout and aiming post come from the
                    // 3D viewmodel geometry; only a small amber dot marks the
                    // aim point on the post so it reads on dark walls.
                    let dot_r = (r.h * 0.0021).clamp(1.3, 2.8);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r * 1.8, 10, [1.0, 0.72, 0.24, 0.22 * a]);
                    push_disc_2d(&mut self.verts_2d, cx, cy, dot_r, 10, [1.0, 0.80, 0.30, 0.96 * a]);
                }
            }
        }
        if game.hitmarker_timer > 0.0 {
            let a = (game.hitmarker_timer / 0.22).clamp(0.0, 1.0);
            let col = if game.hitmarker_kill { [1.0, 0.16, 0.14, a] } else { [0.98, 0.98, 0.96, a] };
            push_hitmarker_x(&mut self.verts_2d, cx, cy, 8.0, 19.0, 2.8, col);
        }
        if game.headshot_toast_timer > 0.0 {
            let a = clamp(game.headshot_toast_timer, 0.0, 1.0);
            push_text_centered(&mut self.verts_2d, "HEADSHOT", cx, cy - 42.0, ts * 0.72, [1.0, 0.76, 0.22, a]);
        }
        if game.loadout.is_reloading() {
            let bw = 110.0;
            let p = game.loadout.reload_progress();
            push_rect(&mut self.verts_2d, cx - bw * 0.5, cy + 44.0, bw, 6.0, [0.06, 0.08, 0.09, 0.72]);
            push_rect(&mut self.verts_2d, cx - bw * 0.5 + 1.0, cy + 45.0, (bw - 2.0) * p, 4.0, [0.96, 0.78, 0.26, 0.96]);
        }

        // 6. Top-left: Minimap / UAV Radar + Objective Header
        let mm_r = u * 0.92;
        let mm_cx = u * 0.28 + mm_r;
        let mm_cy = u * 0.28 + mm_r;
        push_disc_2d(&mut self.verts_2d, mm_cx, mm_cy, mm_r, 24, [0.06, 0.08, 0.10, 0.66]);
        push_ring_2d(&mut self.verts_2d, mm_cx, mm_cy, mm_r, 2.0, 24, if game.uav_timer > 0.0 { [0.35, 0.92, 0.45, 0.92] } else { [0.68, 0.74, 0.72, 0.52] });
        if game.uav_timer > 0.0 {
            let sa = game.uav_sweep_angle;
            push_line(&mut self.verts_2d, mm_cx, mm_cy, mm_cx + sa.cos() * mm_r, mm_cy + sa.sin() * mm_r, 2.0, [0.38, 1.0, 0.48, 0.85]);
        }
        // Plot enemies on radar (always if firing recently/close or UAV active)
        for b in &game.bots {
            if !b.alive {
                continue;
            }
            if game.uav_timer > 0.0 || b.muzzle_flash > 0.0 || b.pos.xz_dist(game.player_pos) < 12.0 {
                let rel = b.pos - game.player_pos;
                let s = mm_r / 28.0;
                let (sy, cy_y) = (-game.yaw).sin_cos();
                let rx = (rel.x * cy_y - rel.z * sy) * s;
                let ry = (rel.x * sy + rel.z * cy_y) * s;
                if rx * rx + ry * ry < (mm_r - 5.0) * (mm_r - 5.0) {
                    push_disc_2d(&mut self.verts_2d, mm_cx + rx, mm_cy + ry, 3.8, 8, [1.0, 0.24, 0.20, 0.95]);
                }
            }
        }
        // Player center chevron
        push_diamond(&mut self.verts_2d, mm_cx, mm_cy, 4.5, [0.42, 0.96, 0.48, 1.0]);

        // Objective & health readout next to minimap
        let ox = mm_cx + mm_r + 12.0;
        let oy = u * 0.28;
        let obj_title = game.mission.state.objective_title();
        let ow = (text_width(obj_title, ts * 0.65) + 22.0).max(u * 2.8);
        push_rect(&mut self.verts_2d, ox, oy, ow, u * 0.96, [0.06, 0.08, 0.09, 0.56]);
        push_rect(&mut self.verts_2d, ox, oy, 3.0, u * 0.96, [0.96, 0.78, 0.24, 0.95]);
        push_text(&mut self.verts_2d, obj_title, ox + 10.0, oy + 6.0, ts * 0.62, [0.96, 0.86, 0.46, 1.0]);
        let hp_pct = clamp(game.hp / game.max_hp, 0.0, 1.0);
        let hp_col = if hp_pct > 0.55 { [0.42, 0.88, 0.42, 0.96] } else if hp_pct > 0.28 { [0.96, 0.72, 0.18, 0.96] } else { [0.94, 0.22, 0.18, 0.96] };
        push_rect(&mut self.verts_2d, ox + 10.0, oy + u * 0.48, ow - 22.0, u * 0.18, [0.16, 0.18, 0.18, 0.85]);
        push_rect(&mut self.verts_2d, ox + 11.0, oy + u * 0.49, (ow - 24.0) * hp_pct, u * 0.16, hp_col);
        push_text(&mut self.verts_2d, &format!("HP {}  FPS {:.0}", game.hp.ceil() as i32, game.measured_fps), ox + 10.0, oy + u * 0.72, ts * 0.50, [0.88, 0.90, 0.88, 0.85]);

        #[cfg(feature = "dev_diagnostics")]
        {
            let d = format!(
                "DIAG {:.1}ms  RSS {}MB  ASSETS {}/{} ERR {}  {}",
                game.diag_frame_ms,
                game.diag_mem_kb / 1024,
                self.diag_assets_loaded,
                self.diag_assets_loaded + self.diag_asset_errors,
                self.diag_asset_errors,
                game.gl_version_label
            );
            push_text(&mut self.verts_2d, &d, ox + 10.0, oy + u * 1.06, ts * 0.44, [0.52, 0.88, 0.96, 0.90]);
        }

        // 7. Zone banner / Checkpoint toast / Radio subtitle
        if game.mission.zone_banner_timer > 0.0 {
            let a = clamp(game.mission.zone_banner_timer / 0.8, 0.0, 1.0);
            let txt = MissionState::zone_name(game.mission.current_zone);
            let bw = text_width(txt, ts * 0.95) + 34.0;
            push_rect(&mut self.verts_2d, cx - bw * 0.5, r.h * 0.14, bw, ts * 11.0, [0.05, 0.07, 0.08, 0.68 * a]);
            push_rect(&mut self.verts_2d, cx - bw * 0.5, r.h * 0.14, bw, 2.5, [0.96, 0.78, 0.24, a]);
            push_text_centered(&mut self.verts_2d, txt, cx, r.h * 0.14 + ts * 2.2, ts * 0.95, [0.98, 0.98, 0.94, a]);
        }
        if game.mission.checkpoint_toast_timer > 0.0 {
            let a = clamp(game.mission.checkpoint_toast_timer, 0.0, 1.0);
            push_text_centered(&mut self.verts_2d, "CHECKPOINT SAVED", cx, r.h * 0.22, ts * 0.70, [0.46, 0.96, 0.50, a]);
        }
        if let Some(ref radio) = game.mission.radio {
            let a = clamp(radio.timer / 0.8, 0.0, 1.0);
            let line = format!("{}: \"{}\"", radio.speaker, radio.text);
            let rs = ts * 0.60;
            let rw = (text_width(&line, rs) + 28.0).min(r.w * 0.82);
            push_rect(&mut self.verts_2d, cx - rw * 0.5, r.h * 0.80, rw, rs * 11.5, [0.05, 0.07, 0.08, 0.72 * a]);
            push_rect(&mut self.verts_2d, cx - rw * 0.5, r.h * 0.80, 3.0, rs * 11.5, [0.40, 0.88, 0.46, a]);
            push_text_centered(&mut self.verts_2d, &line, cx, r.h * 0.80 + rs * 2.4, rs, [0.92, 0.96, 0.90, a]);
        }

        // 8. Bottom-center compact weapon & ammo readout
        let ws = game.loadout.current();
        let wep_w = u * 3.1;
        let wep_y = r.h - u * 0.86;
        push_rect(&mut self.verts_2d, cx - wep_w * 0.5, wep_y, wep_w, u * 0.72, [0.06, 0.08, 0.09, 0.60]);
        push_text(&mut self.verts_2d, game.loadout.active.name(), cx - wep_w * 0.5 + 10.0, wep_y + 5.0, ts * 0.52, [0.92, 0.82, 0.48, 1.0]);
        let acol = if ws.mag == 0 { [0.98, 0.28, 0.22, 1.0] } else { [0.96, 0.98, 0.94, 1.0] };
        push_text(&mut self.verts_2d, &format!("{:02}/{:03}", ws.mag, ws.reserve), cx - wep_w * 0.5 + 10.0, wep_y + u * 0.30, ts * 0.80, acol);
        push_text(&mut self.verts_2d, &format!("F:{} S:{}", game.loadout.frags, game.loadout.tacticals), cx + wep_w * 0.5 - u * 1.15, wep_y + u * 0.34, ts * 0.54, [0.84, 0.88, 0.82, 0.9]);

        // 9. Contextual Breach / Intel button
        if let Some(prompt) = game.mission.context_prompt(game.player_pos) {
            let b = r.btn_interact;
            let bw = (text_width(prompt, ts * 0.72) + 36.0).max(u * 2.8);
            let rect = Rect::new(b.cx - bw * 0.5, b.cy - u * 0.42, bw, u * 0.84);
            push_rect(&mut self.verts_2d, rect.x, rect.y, rect.w, rect.h, [0.82, 0.58, 0.14, 0.86]);
            push_rect_outline(&mut self.verts_2d, rect, 2.5, [1.0, 0.94, 0.65, 1.0]);
            push_text_centered(&mut self.verts_2d, prompt, rect.cx(), rect.cy() - 3.5 * ts * 0.72, ts * 0.72, [0.06, 0.06, 0.06, 1.0]);
        }

        // 9b. Hold/stay progress bars: Gather Intel (5.5s) and Extraction (4.0s).
        // Only shown while inside the interaction radius — leaving the radius
        // resets the timer, so the panel disappears at the same moment.
        match game.mission.state {
            MissionState::IntelAvailable if game.mission.can_interact_intel(game.player_pos) => {
                let p = clamp(game.mission.intel_progress, 0.0, 1.0);
                let remaining = ((1.0 - p) * crate::mission::INTEL_GATHER_SECS).max(0.0);
                let label = format!(
                    "GATHERING INTEL... {}%  {:.1}s",
                    (p * 100.0).round() as i32,
                    remaining
                );
                push_progress_panel(&mut self.verts_2d, cx, r.h * 0.745, u, &label, p, [0.96, 0.78, 0.24]);
            }
            MissionState::ExtractionActive
                if game.player_pos.xz_dist(game.mission.extraction_pos)
                    <= crate::mission::EXTRACTION_RADIUS =>
            {
                let p = clamp(game.mission.extraction_progress, 0.0, 1.0);
                let remaining = ((1.0 - p) * crate::mission::EXTRACTION_HOLD_SECS).max(0.0);
                let label = format!("EXTRACTING... {:.1}s", remaining);
                push_progress_panel(&mut self.verts_2d, cx, r.h * 0.745, u, &label, p, [0.36, 0.92, 0.48]);
            }
            _ => {}
        }

        // 10. Killfeed (top-right below Pause)
        let mut kf_y = r.get(HudElementId::Pause).cy + r.get(HudElementId::Pause).r + 12.0;
        let kfs = ts * 0.50;
        for entry in game.killfeed.iter().rev() {
            let a = clamp(entry.life, 0.0, 1.0);
            let tw = text_width(&entry.text, kfs) + 14.0;
            let x = r.w - tw - 16.0;
            push_rect(&mut self.verts_2d, x, kf_y, tw, kfs * 11.0, [0.05, 0.07, 0.08, 0.58 * a]);
            let col = if entry.accent { [0.98, 0.80, 0.28, a] } else { [0.92, 0.96, 0.90, a] };
            push_text(&mut self.verts_2d, &entry.text, x + 7.0, kf_y + kfs * 2.0, kfs, col);
            kf_y += kfs * 12.0;
        }

        // 11. Customizable Tactical Glass Controls & Original Icons
        self.draw_hud_controls(game, r, false);
        let _ = cam_eye;
    }

    fn draw_hud_controls(&mut self, game: &Game, r: &HudRects, editor_mode: bool) {
        let jc = r.joy_center;
        let jr = r.joy_radius;
        let jop = r.get(HudElementId::Joystick).opacity;
        push_disc_2d(&mut self.verts_2d, jc.x, jc.y, jr, 26, [0.05, 0.07, 0.09, 0.30 * jop]);
        push_ring_2d(&mut self.verts_2d, jc.x, jc.y, jr, 2.5, 26, [0.85, 0.90, 0.88, if game.joy_active || editor_mode { 0.65 * jop } else { 0.38 * jop }]);
        let kx = jc.x + game.joy_knob.x * jr * 0.56;
        let ky = jc.y - game.joy_knob.y * jr * 0.56;
        push_disc_2d(&mut self.verts_2d, kx, ky, jr * 0.34, 20, [0.82, 0.86, 0.84, 0.48 * jop]);
        if editor_mode && game.hud_editor_selected == HudElementId::Joystick {
            push_ring_2d(&mut self.verts_2d, jc.x, jc.y, jr + 5.0, 3.0, 26, [1.0, 0.82, 0.24, 1.0]);
        }

        for id in HudElementId::ALL {
            if id == HudElementId::Joystick {
                continue;
            }
            if !game.settings.peek_enabled && matches!(id, HudElementId::LeanLeft | HudElementId::LeanRight) && !editor_mode {
                continue;
            }
            let b = r.get(id);
            if !b.visible && !editor_mode {
                continue;
            }
            let active = match id {
                HudElementId::Ads => game.ads_blend > 0.35,
                HudElementId::Reload => game.loadout.is_reloading(),
                HudElementId::Crouch => game.crouching,
                HudElementId::LeanLeft => game.lean_active < -0.5,
                HudElementId::LeanRight => game.lean_active > 0.5,
                HudElementId::Sprint => game.sprint_blend > 0.3,
                HudElementId::Killstreak => game.uav_ready || game.uav_timer > 0.0,
                _ => false,
            };
            let selected = editor_mode && game.hud_editor_selected == id;
            let op = if !b.visible && editor_mode { 0.25 } else { b.opacity };
            let bg = if id == HudElementId::Fire {
                [0.78, 0.22, 0.16, 0.56 * op]
            } else if id == HudElementId::Killstreak && game.uav_ready {
                [0.24, 0.72, 0.34, 0.72 * op]
            } else if active {
                [0.88, 0.68, 0.22, 0.62 * op]
            } else {
                [0.06, 0.08, 0.10, 0.52 * op]
            };
            let ring = if selected {
                [1.0, 0.84, 0.24, 1.0]
            } else if active || id == HudElementId::Fire {
                [0.98, 0.90, 0.76, 0.88 * op]
            } else {
                [0.76, 0.82, 0.82, 0.52 * op]
            };
            push_disc_2d(&mut self.verts_2d, b.cx, b.cy, b.r, 22, bg);
            push_ring_2d(&mut self.verts_2d, b.cx, b.cy, b.r, if selected { 3.5 } else { 2.0 }, 22, ring);
            draw_button_icon(&mut self.verts_2d, id, b, op);
        }
    }

    // -----------------------------------------------------------------------
    // Menus & HUD Editor
    // -----------------------------------------------------------------------
    fn draw_start_screen(&mut self, game: &Game, m: &MenuRects) {
        let u = m.u;
        push_grad_rect_h_2d(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.03, 0.05, 0.06, 0.86], [0.03, 0.05, 0.06, 0.36]);
        push_rect(&mut self.verts_2d, 0.0, m.h * 0.13, m.w, 3.0, [0.92, 0.72, 0.22, 0.85]);

        let title_s = (u * 0.125).clamp(4.2, 9.0);
        push_text(&mut self.verts_2d, "MW3RUST", m.w * 0.14, m.h * 0.16, title_s, [0.96, 0.97, 0.94, 1.0]);
        let sub_s = (u * 0.036).clamp(1.8, 3.2);
        push_text(&mut self.verts_2d, "V2.0.0  OPERATION BROKEN IRON", m.w * 0.14, m.h * 0.16 + title_s * 8.2, sub_s, [0.94, 0.76, 0.28, 0.96]);

        let bs = sub_s * 0.92;
        push_menu_btn(&mut self.verts_2d, m.main_campaign, "CAMPAIGN", bs, true);
        let cont_label = if game.save.has_checkpoint { "CONTINUE MISSION" } else { "START MISSION" };
        push_menu_btn(&mut self.verts_2d, m.main_continue, cont_label, bs * 0.85, false);
        push_menu_btn(&mut self.verts_2d, m.main_select, "MISSION SELECT", bs * 0.85, false);
        push_menu_btn(&mut self.verts_2d, m.main_loadout, "LOADOUT", bs * 0.9, false);

        push_menu_btn(&mut self.verts_2d, m.main_settings, "SETTINGS", bs * 0.95, false);
        push_menu_btn(&mut self.verts_2d, m.main_hud, "CUSTOMIZE HUD", bs * 0.85, false);
        push_menu_btn(&mut self.verts_2d, m.main_credits, "CREDITS", bs * 0.9, false);
        push_menu_btn(&mut self.verts_2d, m.main_exit, "EXIT", bs * 0.9, false);

        push_text(&mut self.verts_2d, &format!("{}  |  @DUMXIB", game.gl_version_label), m.w * 0.14, m.h * 0.92, sub_s * 0.72, [0.76, 0.80, 0.78, 0.80]);
    }

    fn draw_mission_select(&mut self, _game: &Game, m: &MenuRects) {
        let ts = (m.u * 0.042).clamp(2.0, 3.6);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.04, 0.06, 0.07, 0.84]);
        push_text_centered(&mut self.verts_2d, "OPERATION BROKEN IRON - SELECT ZONE", m.w * 0.5, m.h * 0.15, ts * 1.1, [0.96, 0.80, 0.30, 1.0]);
        let titles = ["ZONE 1", "ZONE 2", "ZONE 3", "ZONE 4"];
        let names = ["INSERTION ALLEY", "MARKET COURTYARD", "SAFEHOUSE BREACH", "EXTRACTION POINT"];
        for i in 0..4 {
            let r = m.zone_cards[i];
            push_rect(&mut self.verts_2d, r.x, r.y, r.w, r.h, [0.08, 0.10, 0.12, 0.86]);
            push_rect(&mut self.verts_2d, r.x, r.y, r.w, 4.0, [0.94, 0.74, 0.24, 0.95]);
            push_rect_outline(&mut self.verts_2d, r, 2.0, [0.58, 0.64, 0.66, 0.65]);
            push_text_centered(&mut self.verts_2d, titles[i], r.cx(), r.y + r.h * 0.26, ts * 0.95, [0.96, 0.98, 0.94, 1.0]);
            push_text_centered(&mut self.verts_2d, names[i], r.cx(), r.y + r.h * 0.52, ts * 0.52, [0.80, 0.84, 0.80, 0.9]);
            push_text_centered(&mut self.verts_2d, "DEPLOY", r.cx(), r.y + r.h * 0.76, ts * 0.68, [0.46, 0.92, 0.50, 1.0]);
        }
        push_menu_btn(&mut self.verts_2d, m.back_btn, "BACK", ts * 0.82, false);
    }

    fn draw_loadout_screen(&mut self, game: &Game, m: &MenuRects) {
        let ts = (m.u * 0.042).clamp(2.0, 3.6);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.04, 0.06, 0.07, 0.84]);
        push_text_centered(&mut self.verts_2d, "SELECT PRIMARY WEAPON", m.w * 0.5, m.h * 0.15, ts * 1.15, [0.96, 0.80, 0.30, 1.0]);
        for (i, wk) in WeaponKind::ALL.iter().enumerate() {
            let r = m.weapon_cards[i];
            let sel = game.save.selected_weapon == *wk;
            let sp = wk.spec();
            push_rect(&mut self.verts_2d, r.x, r.y, r.w, r.h, if sel { [0.16, 0.22, 0.16, 0.92] } else { [0.08, 0.10, 0.12, 0.86] });
            push_rect(&mut self.verts_2d, r.x, r.y, r.w, 4.0, if sel { [0.46, 0.94, 0.48, 1.0] } else { [0.58, 0.64, 0.66, 0.6] });
            push_rect_outline(&mut self.verts_2d, r, 2.0, if sel { [0.58, 0.96, 0.58, 1.0] } else { [0.48, 0.52, 0.54, 0.6] });
            push_text_centered(&mut self.verts_2d, wk.short_tag(), r.cx(), r.y + r.h * 0.18, ts * 1.0, [0.98, 0.98, 0.94, 1.0]);
            push_text_centered(&mut self.verts_2d, &format!("DMG {:.0}", sp.damage), r.cx(), r.y + r.h * 0.44, ts * 0.58, [0.88, 0.88, 0.82, 0.92]);
            push_text_centered(&mut self.verts_2d, &format!("MAG {}", sp.mag_size), r.cx(), r.y + r.h * 0.58, ts * 0.58, [0.88, 0.88, 0.82, 0.92]);
            push_text_centered(&mut self.verts_2d, &format!("RNG {:.0}M", sp.eff_range), r.cx(), r.y + r.h * 0.72, ts * 0.58, [0.88, 0.88, 0.82, 0.92]);
            if sel {
                push_text_centered(&mut self.verts_2d, "EQUIPPED", r.cx(), r.y + r.h * 0.86, ts * 0.55, [0.48, 0.96, 0.50, 1.0]);
            }
        }
        push_menu_btn(&mut self.verts_2d, m.back_btn, "BACK", ts * 0.82, false);
    }

    fn draw_settings_screen(&mut self, game: &Game, m: &MenuRects) {
        let ts = (m.u * 0.036).clamp(1.8, 3.0);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.04, 0.05, 0.06, 0.90]);
        push_text_centered(&mut self.verts_2d, "SETTINGS", m.w * 0.5, m.h * 0.06, ts * 1.35, [0.96, 0.80, 0.30, 1.0]);

        for (i, tab) in SettingsTab::ALL.iter().enumerate() {
            let active = game.settings_tab == *tab;
            push_menu_btn(&mut self.verts_2d, m.settings_tabs[i], tab.label(), ts * 0.82, active);
        }

        let s = &game.settings;
        match game.settings_tab {
            SettingsTab::Video => {
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[0], "FPS LIMIT", s.fps_limit.label(), ts);
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[1], "GRAPHICS PRESET", s.graphics.label(), ts);
                let gp = s.graphics.params();
                draw_info_row(&mut self.verts_2d, m.settings_rows[2], "RES SCALE", &format!("{:.0}%", gp.resolution_scale * 100.0), ts);
                draw_info_row(&mut self.verts_2d, m.settings_rows[3], "MIPMAPS / SPECULAR", if gp.use_mipmaps { "ON" } else { "OFF" }, ts);
                draw_info_row(&mut self.verts_2d, m.settings_rows[4], "PARTICLE / DECAL CAP", &format!("{} / {}", gp.max_particles, gp.max_decals), ts);
            }
            SettingsTab::Audio => {
                draw_slider_row(&mut self.verts_2d, m.settings_rows[0], "MASTER VOLUME", s.audio.master, ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[1], "GUN / SFX", s.audio.sfx, ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[2], "HITMARKER", s.audio.hitmarker, ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[3], "ENVIRONMENT", s.audio.environment, ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[4], "RADIO", s.audio.radio, ts);
            }
            SettingsTab::Sensitivity => {
                let norm = |v: f32| clamp((v - 0.2) / 2.0, 0.0, 1.0);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[0], "FREE LOOK", norm(s.sensitivity.free_look), ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[1], "HIP-FIRE", norm(s.sensitivity.hip_fire), ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[2], "ADS", norm(s.sensitivity.ads), ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[3], "RED-DOT", norm(s.sensitivity.red_dot), ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[4], "IRON SIGHT", norm(s.sensitivity.iron_sight), ts);
                draw_slider_row(&mut self.verts_2d, m.settings_rows[5], "TACTICAL SCOPE", norm(s.sensitivity.tactical_scope), ts);
            }
            SettingsTab::Controls => {
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[0], "ADS MODE", s.ads_mode.label(), ts);
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[1], "PEEK AND FIRE", if s.peek_enabled { "ENABLED" } else { "DISABLED" }, ts);
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[2], "PEEK MODE", s.peek_mode.label(), ts);
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[3], "AUTO-ADS ON PEEK", if s.auto_ads_on_peek { "ON" } else { "OFF" }, ts);
                let g_label = if !game.gyro_available {
                    "N/A"
                } else if s.gyroscope_enabled {
                    "ON"
                } else {
                    "OFF"
                };
                draw_toggle_row(&mut self.verts_2d, m.settings_rows[4], "GYROSCOPE", g_label, ts);
            }
        }

        push_menu_btn(&mut self.verts_2d, m.back_btn, "SAVE & BACK", ts * 0.80, false);
        push_menu_btn(&mut self.verts_2d, m.settings_hud_btn, "CUSTOMIZE HUD", ts * 0.80, true);
    }

    fn draw_hud_editor(&mut self, game: &Game, h: &HudRects, m: &MenuRects) {
        let ts = (m.u * 0.032).clamp(1.6, 2.8);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.03, 0.04, 0.05, 0.62]);
        self.draw_hud_controls(game, h, true);

        // Top control toolbar
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.ed_scale_bar.y + m.ed_scale_bar.h + 10.0, [0.06, 0.08, 0.10, 0.90]);
        push_menu_btn(&mut self.verts_2d, m.ed_save, "SAVE", ts * 0.82, true);
        push_menu_btn(&mut self.verts_2d, m.ed_load, "LOAD", ts * 0.82, false);
        push_menu_btn(&mut self.verts_2d, m.ed_reset, "RESET", ts * 0.82, false);
        let sel = game.hud_editor_selected;
        let e = game.hud_cfg.get(sel);
        push_menu_btn(&mut self.verts_2d, m.ed_vis, if e.visible { "HIDE" } else { "SHOW" }, ts * 0.82, false);
        push_menu_btn(&mut self.verts_2d, m.ed_done, "DONE", ts * 0.82, true);

        push_text_centered(&mut self.verts_2d, &format!("DRAG: {}", sel.label()), m.w * 0.5, m.ed_save.cy() - 3.5 * ts, ts * 0.78, [0.98, 0.82, 0.28, 1.0]);

        let st = clamp((e.scale - 0.60) / 1.25, 0.0, 1.0);
        let ot = clamp((e.opacity - 0.25) / 0.75, 0.0, 1.0);
        draw_inline_bar(&mut self.verts_2d, m.ed_scale_bar, "SCALE", st, ts * 0.68);
        draw_inline_bar(&mut self.verts_2d, m.ed_opacity_bar, "OPACITY", ot, ts * 0.68);
    }

    fn draw_pause_screen(&mut self, m: &MenuRects) {
        let ts = (m.u * 0.042).clamp(2.0, 3.4);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.03, 0.05, 0.06, 0.76]);
        push_text_centered(&mut self.verts_2d, "PAUSED", m.w * 0.5, m.h * 0.14, ts * 1.45, [0.96, 0.98, 0.94, 1.0]);
        push_menu_btn(&mut self.verts_2d, m.pause_resume, "RESUME", ts * 0.9, true);
        push_menu_btn(&mut self.verts_2d, m.pause_settings, "SETTINGS", ts * 0.85, false);
        push_menu_btn(&mut self.verts_2d, m.pause_hud, "CUSTOMIZE HUD", ts * 0.80, false);
        push_menu_btn(&mut self.verts_2d, m.pause_checkpoint, "LOAD CHECKPOINT", ts * 0.78, false);
        push_menu_btn(&mut self.verts_2d, m.pause_restart, "RESTART MISSION", ts * 0.78, false);
        push_menu_btn(&mut self.verts_2d, m.pause_menu, "MAIN MENU", ts * 0.80, false);
    }

    fn draw_mission_complete(&mut self, game: &Game, m: &MenuRects) {
        let cx = m.w * 0.5;
        let ts = (m.u * 0.042).clamp(2.0, 3.5);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.04, 0.08, 0.06, 0.88]);
        push_text_centered(&mut self.verts_2d, "MISSION COMPLETE", cx, m.h * 0.10, ts * 1.5, [0.46, 0.96, 0.50, 1.0]);
        let st = &game.mission.stats;
        let (rating, _) = st.rating();
        let mins = (st.elapsed_secs as u32) / 60;
        let secs = (st.elapsed_secs as u32) % 60;

        let pw = (m.w * 0.52).clamp(300.0, 560.0);
        let px = cx - pw * 0.5;
        let py = m.h * 0.22;
        push_rect(&mut self.verts_2d, px, py, pw, m.h * 0.36, [0.06, 0.09, 0.08, 0.85]);
        push_rect(&mut self.verts_2d, px, py, pw, 3.0, [0.46, 0.96, 0.50, 1.0]);
        let step = m.h * 0.052;
        push_text_centered(&mut self.verts_2d, &format!("TIME: {:02}:{:02}", mins, secs), cx, py + step * 0.7, ts * 0.76, [0.94, 0.96, 0.92, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("ELIMINATIONS: {}  (HS: {})", st.kills, st.headshots), cx, py + step * 1.7, ts * 0.76, [0.94, 0.96, 0.92, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("ACCURACY: {:.0}%  BREACHES: {}", st.accuracy_pct(), st.breaches), cx, py + step * 2.7, ts * 0.76, [0.94, 0.96, 0.92, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("RATING: {}", rating), cx, py + step * 3.8, ts * 1.15, [0.98, 0.80, 0.28, 1.0]);
        push_text_centered(&mut self.verts_2d, "CREDITS: @DUMXIB", cx, py + step * 5.2, ts * 0.65, [0.70, 0.92, 0.72, 0.92]);

        push_menu_btn(&mut self.verts_2d, m.end_primary, "PLAY AGAIN", ts * 0.9, true);
        push_menu_btn(&mut self.verts_2d, m.end_secondary, "MISSION SELECT", ts * 0.82, false);
        push_menu_btn(&mut self.verts_2d, m.end_menu, "MAIN MENU", ts * 0.82, false);
    }

    fn draw_game_over(&mut self, game: &Game, m: &MenuRects) {
        let cx = m.w * 0.5;
        let ts = (m.u * 0.042).clamp(2.0, 3.5);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.10, 0.03, 0.03, 0.84]);
        push_text_centered(&mut self.verts_2d, "KIA - MISSION FAILED", cx, m.h * 0.16, ts * 1.4, [0.98, 0.30, 0.24, 1.0]);
        let st = &game.mission.stats;
        push_text_centered(&mut self.verts_2d, &format!("ZONE {}  |  ELIMINATIONS: {}  |  SCORE: {}", game.mission.current_zone, st.kills, game.score), cx, m.h * 0.36, ts * 0.80, [0.94, 0.94, 0.90, 1.0]);
        push_menu_btn(&mut self.verts_2d, m.end_primary, "RETRY CHECKPOINT", ts * 0.85, true);
        push_menu_btn(&mut self.verts_2d, m.end_secondary, "RESTART MISSION", ts * 0.82, false);
        push_menu_btn(&mut self.verts_2d, m.end_menu, "MAIN MENU", ts * 0.82, false);
    }

    fn draw_credits_screen(&mut self, m: &MenuRects) {
        let cx = m.w * 0.5;
        let ts = (m.u * 0.044).clamp(2.0, 3.6);
        push_rect(&mut self.verts_2d, 0.0, 0.0, m.w, m.h, [0.04, 0.06, 0.07, 0.88]);
        push_rect(&mut self.verts_2d, cx - (m.w * 0.26).clamp(180.0, 360.0), m.h * 0.285, (m.w * 0.52).clamp(360.0, 720.0), 2.5, [0.96, 0.80, 0.30, 0.75]);
        push_text_centered(&mut self.verts_2d, "CREDITS", cx, m.h * 0.18, ts * 1.4, [0.96, 0.80, 0.30, 1.0]);
        push_text_centered(&mut self.verts_2d, "INSTAGRAM: @dumxib", cx, m.h * 0.38, ts * 1.0, [0.98, 0.98, 0.94, 1.0]);
        push_text_centered(&mut self.verts_2d, "GITHUB: uknwme5", cx, m.h * 0.46, ts * 1.0, [0.72, 0.92, 0.76, 1.0]);
        push_text_centered(&mut self.verts_2d, "MW3RUST V2.0.0 - OPERATION BROKEN IRON", cx, m.h * 0.61, ts * 0.68, [0.72, 0.92, 0.74, 0.95]);
        push_text_centered(&mut self.verts_2d, "CUSTOM PURE-RUST ENGINE + OPENGL ES + OPENSL ES", cx, m.h * 0.68, ts * 0.56, [0.82, 0.86, 0.82, 0.88]);
        push_menu_btn(&mut self.verts_2d, m.back_btn, "BACK", ts * 0.82, true);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let gl = &self.gl;
            (gl.glDeleteTextures)(TEX_COUNT as GLsizei, self.albedo_tex.as_ptr());
            (gl.glDeleteTextures)(TEX_COUNT as GLsizei, self.normal_tex.as_ptr());
            let vbos = [self.vbo_static, self.vbo_dyn, self.vbo_scratch_3d, self.vbo_scratch_2d];
            (gl.glDeleteBuffers)(4, vbos.as_ptr());
            (gl.glDeleteProgram)(self.prog_3d);
            (gl.glDeleteProgram)(self.prog_2d);
            if self.shadows_enabled {
                (gl.glDeleteFramebuffers)(1, &self.shadow_fbo);
                (gl.glDeleteTextures)(1, &self.shadow_tex);
                (gl.glDeleteProgram)(self.prog_shadow);
            }
            for &(alb, nrm) in self.model_textures.values() {
                if alb != 0 {
                    (gl.glDeleteTextures)(1, &alb);
                }
                if nrm != 0 && nrm != alb {
                    (gl.glDeleteTextures)(1, &nrm);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

unsafe fn upload_tex(gl: &Gl, tex: GLuint, data: &[u8], mipmaps: bool) {
    (gl.glBindTexture)(GL_TEXTURE_2D, tex);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    (gl.glTexImage2D)(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        TEX_SIZE as GLsizei,
        TEX_SIZE as GLsizei,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        data.as_ptr() as *const c_void,
    );
    if mipmaps {
        if let Some(gm) = gl.glGenerateMipmap {
            gm(GL_TEXTURE_2D);
            (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
            return;
        }
    }
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
}

unsafe fn upload_rgba_tex(gl: &Gl, tex: GLuint, rgba: &[u8], w: u32, h: u32, mipmaps: bool) {
    (gl.glBindTexture)(GL_TEXTURE_2D, tex);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    (gl.glTexImage2D)(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        w as GLsizei,
        h as GLsizei,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        rgba.as_ptr() as *const c_void,
    );
    if mipmaps {
        if let Some(gm) = gl.glGenerateMipmap {
            gm(GL_TEXTURE_2D);
            (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
            return;
        }
    }
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
}

unsafe fn shader_info_log(gl: &Gl, sh: GLuint) -> String {
    let Some(get_log) = gl.glGetShaderInfoLog else {
        return String::new();
    };
    let mut len = 0;
    (gl.glGetShaderiv)(sh, GL_INFO_LOG_LENGTH, &mut len);
    if len <= 1 {
        return String::new();
    }
    let mut buf = vec![0u8; len as usize];
    let mut written = 0;
    get_log(sh, len, &mut written, buf.as_mut_ptr() as *mut GLchar);
    let end = (written.max(0) as usize).min(buf.len().saturating_sub(1));
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

unsafe fn program_info_log(gl: &Gl, prog: GLuint) -> String {
    let Some(get_log) = gl.glGetProgramInfoLog else {
        return String::new();
    };
    let mut len = 0;
    (gl.glGetProgramiv)(prog, GL_INFO_LOG_LENGTH, &mut len);
    if len <= 1 {
        return String::new();
    }
    let mut buf = vec![0u8; len as usize];
    let mut written = 0;
    get_log(prog, len, &mut written, buf.as_mut_ptr() as *mut GLchar);
    let end = (written.max(0) as usize).min(buf.len().saturating_sub(1));
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

unsafe fn compile_shader(gl: &Gl, kind: GLenum, src: &str) -> Option<GLuint> {
    let sh = (gl.glCreateShader)(kind);
    let c = CString::new(src).ok()?;
    let ptr = c.as_ptr();
    (gl.glShaderSource)(sh, 1, &ptr, ptr::null());
    (gl.glCompileShader)(sh);
    let mut ok = 0;
    (gl.glGetShaderiv)(sh, GL_COMPILE_STATUS, &mut ok);
    if ok == 0 {
        log_err(&format!(
            "Shader compile failed ({}, id={}): {}",
            if kind == GL_VERTEX_SHADER { "vertex" } else { "fragment" },
            sh,
            shader_info_log(gl, sh)
        ));
        (gl.glDeleteShader)(sh);
        return None;
    }
    Some(sh)
}

unsafe fn compile_program(gl: &Gl, vs_src: &str, fs_src: &str, attribs: &[(GLuint, &str)]) -> Option<GLuint> {
    let vs = compile_shader(gl, GL_VERTEX_SHADER, vs_src)?;
    let fs = match compile_shader(gl, GL_FRAGMENT_SHADER, fs_src) {
        Some(s) => s,
        None => {
            (gl.glDeleteShader)(vs);
            return None;
        }
    };
    let prog = (gl.glCreateProgram)();
    (gl.glAttachShader)(prog, vs);
    (gl.glAttachShader)(prog, fs);
    for &(idx, name) in attribs {
        let c = CString::new(name).ok()?;
        (gl.glBindAttribLocation)(prog, idx, c.as_ptr());
    }
    (gl.glLinkProgram)(prog);
    (gl.glDeleteShader)(vs);
    (gl.glDeleteShader)(fs);
    let mut ok = 0;
    (gl.glGetProgramiv)(prog, GL_LINK_STATUS, &mut ok);
    if ok == 0 {
        log_err(&format!("Program link failed (id={}): {}", prog, program_info_log(gl, prog)));
        (gl.glDeleteProgram)(prog);
        return None;
    }
    Some(prog)
}

/// Albedo textures average ~0.36-0.55 and Kd is already baked into vertex
/// colour, so Kd * tex lands too dark. These gains re-normalise it: the enemy
/// palette stays readable olive/khaki against grey road and walls, and the
/// viewmodel finishes never crush to black.
const ENEMY_ALBEDO_GAIN: f32 = 3.4;
const ENEMY_FILL: f32 = 0.34;
const VIEWMODEL_ALBEDO_GAIN: f32 = 4.2;
const VIEWMODEL_FILL: f32 = 0.34;
const MODEL_TINT_MAX: f32 = 2.2;
/// Uniform scale applied to real .obj viewmodels (models are ~1.1 m long with
/// forearms; scaling keeps them from filling the screen or clipping geometry).
const VIEWMODEL_SCALE: f32 = 0.85;

/// Camera-space rest position of the real .obj viewmodel. Hip-fire is shifted
/// right (+X) and down (-Y) from the ADS pose, matching geometry::push_viewmodel.
fn viewmodel_rest_pos(kind: WeaponKind, ads: f32) -> (f32, f32, f32) {
    // (hip pose, ADS pose) in camera space. Hip-fire sits lower-right and well
    // in front of the near plane; ADS raises the sight line onto screen centre
    // (optic centre local Y * VIEWMODEL_SCALE) so every weapon points at the
    // crosshair through the full smooth ADS blend.
    let ((hx, hy, hz), (ax, ay, az)) = match kind {
        WeaponKind::M4a1 => ((0.17, -0.19, -0.52), (0.0, -0.075, -0.46)),
        WeaponKind::Acr => ((0.17, -0.19, -0.52), (0.0, -0.082, -0.46)),
        WeaponKind::Shotgun => ((0.17, -0.17, -0.52), (0.0, -0.041, -0.46)),
        WeaponKind::Rpg => ((0.17, -0.17, -0.50), (0.0, -0.081, -0.46)),
    };
    let t = clamp(ads, 0.0, 1.0);
    (lerp(hx, ax, t), lerp(hy, ay, t), lerp(hz, az, t))
}

/// Grounded, animated transform for real `.obj` enemy soldiers. Origin of the
/// mesh is between the soles (y = 0) so feet stay planted on the road:
/// idle sways gently, walking adds a small upward step lift and yaw sway,
/// crouch squashes toward the feet (never through them), and the death fall
/// rotates backward with a lift that keeps the back/stock above ground.
fn bot_model_transform(bot: &Bot, real_time: f32) -> Mat4 {
    let death = clamp(bot.death_anim, 0.0, 1.0);
    let alive = 1.0 - death;
    let death_tilt = death * std::f32::consts::FRAC_PI_2;
    let flinch_back = (bot.flinch_timer * 5.0).clamp(0.0, 1.0) * 0.16 * alive;
    let tilt = death_tilt + flinch_back;
    let phase = real_time * 1.65 + bot.id as f32 * 0.73;
    let idle = phase.sin() * 0.008 * (1.0 - bot.aim_blend * 0.6) * alive;
    let walk = bot.walk_phase.sin() * bot.move_blend * alive;
    let step_lift = (bot.walk_phase * 2.0).sin().abs() * bot.move_blend * 0.018 * alive;
    let idle_lift = phase.sin().max(0.0) * 0.0025 * alive;
    let tilt_lift = tilt.sin().abs() * 0.16;
    let crouch = bot.crouch_blend * alive;
    let y_scale = 1.0 - crouch * 0.22;
    let yaw = bot.yaw
        + walk * 0.05
        + idle * 0.35
        + (phase * 0.5).sin() * bot.aim_blend * 0.006 * alive;
    let pos = bot.pos + Vec3::new(idle + walk * 0.012, step_lift + idle_lift + tilt_lift, 0.0);
    Mat4::translation(pos)
        .mul(Mat4::rotate_y(yaw))
        .mul(Mat4::rotate_x(tilt))
        .mul(Mat4::scale(Vec3::new(1.0, y_scale, 1.0)))
}

struct ModelUniforms {
    use_tex: GLint,
    roughness: GLint,
    metallic: GLint,
    tex: GLint,
    norm_tex: GLint,
    fill: GLint,
}

/// Draw a loaded `.obj` model with per-material PBR uniforms and bundled
/// albedo/normal textures. Missing texture maps fall back to vertex colours.
unsafe fn draw_model_materials(
    gl: &Gl,
    verts: &mut Vec<Vert3D>,
    vbo: GLuint,
    model: &Model,
    transform: &Mat4,
    u: &ModelUniforms,
    textures: &HashMap<String, (GLuint, GLuint)>,
    albedo_gain: f32,
    fill: f32,
) {
    bind_vert3d_layout(gl, vbo);
    (gl.glUniform1f)(u.fill, fill);
    for mesh in &model.meshes {
        let mat = mesh.material_id.and_then(|i| model.materials.get(i));
        let tex_pair = mat
            .and_then(|m| m.diffuse_tex.as_ref())
            .and_then(|name| textures.get(name));
        let gain = if tex_pair.is_some() { albedo_gain } else { 1.0 };

        verts.clear();
        for v in &mesh.verts {
            let p = transform.transform_point(Vec3::new(v.pos[0], v.pos[1], v.pos[2]));
            let n = transform.transform_dir(Vec3::new(v.norm[0], v.norm[1], v.norm[2]));
            let nl = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt().max(1e-6);
            verts.push(Vert3D {
                pos: [p.x, p.y, p.z],
                norm: [n.x / nl, n.y / nl, n.z / nl],
                uv: v.uv,
                col: [
                    (v.col[0] * gain).min(MODEL_TINT_MAX),
                    (v.col[1] * gain).min(MODEL_TINT_MAX),
                    (v.col[2] * gain).min(MODEL_TINT_MAX),
                    v.col[3],
                ],
            });
        }
        if verts.is_empty() {
            continue;
        }
        let (rough, met) = mat.map(|m| (m.roughness, m.metallic)).unwrap_or((0.6, 0.1));
        (gl.glUniform1f)(u.use_tex, if tex_pair.is_some() { 1.0 } else { 0.0 });
        (gl.glUniform1f)(u.roughness, rough);
        (gl.glUniform1f)(u.metallic, met);
        if let Some(&(alb, nrm)) = tex_pair {
            (gl.glActiveTexture)(GL_TEXTURE0);
            (gl.glBindTexture)(GL_TEXTURE_2D, alb);
            (gl.glActiveTexture)(GL_TEXTURE1);
            (gl.glBindTexture)(GL_TEXTURE_2D, nrm);
            (gl.glActiveTexture)(GL_TEXTURE0);
        }
        (gl.glBindBuffer)(GL_ARRAY_BUFFER, vbo);
        (gl.glBufferData)(
            GL_ARRAY_BUFFER,
            (verts.len() * std::mem::size_of::<Vert3D>()) as GLsizeiptr,
            verts.as_ptr() as *const c_void,
            GL_DYNAMIC_DRAW,
        );
        (gl.glDrawArrays)(GL_TRIANGLES, 0, verts.len() as GLsizei);
    }
    // Restore a neutral material so metallic/fill never leak into the next draw.
    (gl.glUniform1f)(u.fill, 0.0);
    (gl.glUniform1f)(u.roughness, 0.85);
    (gl.glUniform1f)(u.metallic, 0.0);
    // Unlit FX drawn afterwards must not sample the last bound model texture.
    (gl.glUniform1f)(u.use_tex, 0.0);
}

/// Draw a loaded `.obj` model into the shadow map pass (aPos only).
unsafe fn draw_model_shadow(
    gl: &Gl,
    verts: &mut Vec<Vert3D>,
    vbo: GLuint,
    model: &Model,
    transform: &Mat4,
) {
    verts.clear();
    transform_model_vertices(model, transform, verts);
    if verts.is_empty() {
        return;
    }
    (gl.glBindBuffer)(GL_ARRAY_BUFFER, vbo);
    (gl.glBufferData)(
        GL_ARRAY_BUFFER,
        (verts.len() * std::mem::size_of::<Vert3D>()) as GLsizeiptr,
        verts.as_ptr() as *const c_void,
        GL_DYNAMIC_DRAW,
    );
    (gl.glDrawArrays)(GL_TRIANGLES, 0, verts.len() as GLsizei);
}

unsafe fn bind_vert3d_layout(gl: &Gl, vbo: GLuint) {
    (gl.glBindBuffer)(GL_ARRAY_BUFFER, vbo);
    let stride = std::mem::size_of::<Vert3D>() as GLsizei;
    (gl.glEnableVertexAttribArray)(0);
    (gl.glEnableVertexAttribArray)(1);
    (gl.glEnableVertexAttribArray)(2);
    (gl.glEnableVertexAttribArray)(3);
    (gl.glVertexAttribPointer)(0, 3, GL_FLOAT, 0, stride, 0 as *const c_void);
    (gl.glVertexAttribPointer)(1, 3, GL_FLOAT, 0, stride, 12 as *const c_void);
    (gl.glVertexAttribPointer)(2, 2, GL_FLOAT, 0, stride, 24 as *const c_void);
    (gl.glVertexAttribPointer)(3, 4, GL_FLOAT, 0, stride, 32 as *const c_void);
}

fn pick_four_lights(game: &Game, max_count: usize) -> [(Vec3, [f32; 3], f32); 4] {
    let mut out = [(Vec3::ZERO, [0.0; 3], 0.0); 4];
    let mut cands: Vec<(Vec3, [f32; 3], f32)> = Vec::with_capacity(12);
    for f in &game.flashes {
        let s = f.intensity * (f.life / f.max_life).clamp(0.0, 1.0);
        cands.push((f.pos, f.color, s));
    }
    for &(p, c, i) in &game.map.tactical_lights {
        let d = p.xz_dist(game.player_pos);
        if d < 32.0 {
            cands.push((p, c, i * (1.0 - d / 36.0)));
        }
    }
    cands.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for (i, l) in cands.into_iter().take(max_count.min(4)).enumerate() {
        out[i] = l;
    }
    out
}

#[inline]
fn in_view(cam: Vec3, fwd: Vec3, p: Vec3, max_d: f32, dot_min: f32) -> bool {
    let d = p - cam;
    let dist_sq = d.len_sq();
    if dist_sq > max_d * max_d {
        return false;
    }
    if dist_sq < 25.0 {
        return true;
    }
    let dir = d * (1.0 / dist_sq.sqrt());
    dir.dot(fwd) > dot_min
}

fn project_to_screen(vp: &Mat4, world: Vec3, w: f32, h: f32) -> Option<(f32, f32)> {
    let m = vp.0;
    let cx = m[0] * world.x + m[4] * world.y + m[8] * world.z + m[12];
    let cy = m[1] * world.x + m[5] * world.y + m[9] * world.z + m[13];
    let cw = m[3] * world.x + m[7] * world.y + m[11] * world.z + m[15];
    if cw <= 0.05 {
        return None;
    }
    let nx = cx / cw;
    let ny = cy / cw;
    Some(((nx * 0.5 + 0.5) * w, (0.5 - ny * 0.5) * h))
}

fn push_quad_up(out: &mut Vec<Vert3D>, min: Vec3, max: Vec3, uv_scale: f32, col: [f32; 4]) {
    let y = min.y;
    let (u0, u1) = (min.x * uv_scale, max.x * uv_scale);
    let (v0, v1) = (min.z * uv_scale, max.z * uv_scale);
    let n = [0.0, 1.0, 0.0];
    let a = Vert3D { pos: [min.x, y, max.z], norm: n, uv: [u0, v1], col };
    let b = Vert3D { pos: [max.x, y, max.z], norm: n, uv: [u1, v1], col };
    let c = Vert3D { pos: [max.x, y, min.z], norm: n, uv: [u1, v0], col };
    let d = Vert3D { pos: [min.x, y, min.z], norm: n, uv: [u0, v0], col };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_decal(out: &mut Vec<Vert3D>, p: Vec3, n: Vec3, half: f32, col: [f32; 4]) {
    let ref_v = if n.y.abs() > 0.85 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::UP };
    let r = n.cross(ref_v).normalize_or_zero() * half;
    let u = r.cross(n).normalize_or_zero() * half;
    let na = [n.x, n.y, n.z];
    let p0 = p - r - u;
    let p1 = p + r - u;
    let p2 = p + r + u;
    let p3 = p - r + u;
    out.extend_from_slice(&[
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: na, uv: [0.0, 0.0], col },
        Vert3D { pos: [p1.x, p1.y, p1.z], norm: na, uv: [1.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: na, uv: [1.0, 1.0], col },
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: na, uv: [0.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: na, uv: [1.0, 1.0], col },
        Vert3D { pos: [p3.x, p3.y, p3.z], norm: na, uv: [0.0, 1.0], col },
    ]);
}

fn push_aabb_textured(out: &mut Vec<Vert3D>, b: Aabb, uv_s: f32, col: [f32; 4]) {
    let (x0, y0, z0) = (b.min.x, b.min.y, b.min.z);
    let (x1, y1, z1) = (b.max.x, b.max.y, b.max.z);
    let w = (x1 - x0) * uv_s;
    let h = (y1 - y0) * uv_s;
    let d = (z1 - z0) * uv_s;
    let s = b.size();
    let stretch = uv_s < 0.65 && s.y > 1.8 && (s.x < 0.35 || s.z < 0.35);
    let (uf_x, vf_y) = if stretch { (1.0, 1.0) } else { (w, h) };
    let (us_z, vs_y) = if stretch { (1.0, 1.0) } else { (d, h) };

    let push_face = |out: &mut Vec<Vert3D>, p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], n: [f32; 3], u1: f32, v1: f32| {
        out.extend_from_slice(&[
            Vert3D { pos: p0, norm: n, uv: [0.0, v1], col },
            Vert3D { pos: p1, norm: n, uv: [u1, v1], col },
            Vert3D { pos: p2, norm: n, uv: [u1, 0.0], col },
            Vert3D { pos: p0, norm: n, uv: [0.0, v1], col },
            Vert3D { pos: p2, norm: n, uv: [u1, 0.0], col },
            Vert3D { pos: p3, norm: n, uv: [0.0, 0.0], col },
        ]);
    };
    push_face(out, [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0.0, 0.0, 1.0], uf_x, vf_y);
    push_face(out, [x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0.0, 0.0, -1.0], uf_x, vf_y);
    push_face(out, [x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1.0, 0.0, 0.0], us_z, vs_y);
    push_face(out, [x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1.0, 0.0, 0.0], us_z, vs_y);
    push_face(out, [x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0.0, 1.0, 0.0], w, d);
    push_face(out, [x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0.0, -1.0, 0.0], w, d);
}

fn push_box_simple(out: &mut Vec<Vert3D>, center: Vec3, size: Vec3, col: [f32; 4]) {
    push_aabb_textured(out, Aabb::from_center_size(center, size), 1.0, col);
}

fn push_tracer(out: &mut Vec<Vert3D>, a: Vec3, b: Vec3, half_w: f32, col: [f32; 4]) {
    let dir = (b - a).normalize_or_zero();
    let up = if dir.y.abs() > 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::UP };
    let side = dir.cross(up).normalize_or_zero() * half_w;
    let n = [0.0, 1.0, 0.0];
    let (p0, p1, p2, p3) = (a - side, a + side, b + side, b - side);
    out.extend_from_slice(&[
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [p1.x, p1.y, p1.z], norm: n, uv: [1.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [p3.x, p3.y, p3.z], norm: n, uv: [0.0, 1.0], col },
    ]);
}

// ---------------------------------------------------------------------------
// 2D Original Icon & UI Drawing Primitives
// ---------------------------------------------------------------------------

fn draw_button_icon(out: &mut Vec<Vert2D>, id: HudElementId, b: ButtonCircle, op: f32) {
    let c = [0.96, 0.98, 0.96, 0.95 * op];
    let s = b.r * 0.42;
    let (cx, cy) = (b.cx, b.cy);
    match id {
        HudElementId::Fire => {
            // Original bullet projectile silhouette
            push_rect(out, cx - s * 0.25, cy - s * 0.35, s * 0.5, s * 0.95, c);
            push_disc_2d(out, cx, cy - s * 0.35, s * 0.25, 10, c);
            push_rect(out, cx - s * 0.32, cy + s * 0.52, s * 0.64, s * 0.16, c);
        }
        HudElementId::Ads => {
            // Optic red-dot ring + center reticle
            push_ring_2d(out, cx, cy, s * 0.85, 2.5, 16, c);
            push_disc_2d(out, cx, cy, 3.2, 8, [1.0, 0.28, 0.22, 0.96 * op]);
            push_line(out, cx - s, cy, cx - s * 0.4, cy, 2.0, c);
            push_line(out, cx + s * 0.4, cy, cx + s, cy, 2.0, c);
        }
        HudElementId::Reload => {
            // Curved reload arc
            push_ring_2d(out, cx, cy, s * 0.68, 2.6, 14, c);
            push_rect(out, cx + s * 0.35, cy - s * 0.45, s * 0.48, s * 0.48, [0.06, 0.08, 0.10, 0.9]);
            push_diamond(out, cx + s * 0.38, cy - s * 0.60, s * 0.26, c);
        }
        HudElementId::Jump => {
            // Upward chevron
            push_line(out, cx - s * 0.65, cy + s * 0.25, cx, cy - s * 0.45, 3.0, c);
            push_line(out, cx, cy - s * 0.45, cx + s * 0.65, cy + s * 0.25, 3.0, c);
        }
        HudElementId::Crouch => {
            // Downward chevron
            push_line(out, cx - s * 0.65, cy - s * 0.25, cx, cy + s * 0.45, 3.0, c);
            push_line(out, cx, cy + s * 0.45, cx + s * 0.65, cy - s * 0.25, 3.0, c);
        }
        HudElementId::Slide => {
            push_line(out, cx - s * 0.6, cy - s * 0.35, cx + s * 0.5, cy + s * 0.35, 3.2, c);
            push_rect(out, cx - s * 0.7, cy + s * 0.45, s * 1.4, 2.6, c);
        }
        HudElementId::LeanLeft => {
            push_line(out, cx + s * 0.35, cy - s * 0.55, cx - s * 0.4, cy, 3.0, c);
            push_line(out, cx - s * 0.4, cy, cx + s * 0.35, cy + s * 0.55, 3.0, c);
        }
        HudElementId::LeanRight => {
            push_line(out, cx - s * 0.35, cy - s * 0.55, cx + s * 0.4, cy, 3.0, c);
            push_line(out, cx + s * 0.4, cy, cx - s * 0.35, cy + s * 0.55, 3.0, c);
        }
        HudElementId::Frag => {
            // Original grenade icon
            push_disc_2d(out, cx, cy + s * 0.12, s * 0.58, 12, c);
            push_rect(out, cx - s * 0.22, cy - s * 0.72, s * 0.44, s * 0.34, c);
            push_ring_2d(out, cx + s * 0.35, cy - s * 0.56, s * 0.22, 1.8, 10, c);
        }
        HudElementId::Tactical => {
            // Smoke canister cylinder
            push_rect(out, cx - s * 0.32, cy - s * 0.6, s * 0.64, s * 1.2, c);
            push_rect(out, cx - s * 0.32, cy - s * 0.15, s * 0.64, s * 0.25, [0.35, 0.85, 0.96, 0.95 * op]);
        }
        HudElementId::Switch => {
            // Dual weapon swap bars
            push_rect(out, cx - s * 0.7, cy - s * 0.42, s * 1.1, s * 0.26, c);
            push_rect(out, cx - s * 0.4, cy + s * 0.16, s * 1.1, s * 0.26, c);
        }
        HudElementId::Sprint => {
            // Double forward sprint chevron
            push_line(out, cx - s * 0.4, cy - s * 0.5, cx + s * 0.1, cy, 2.8, c);
            push_line(out, cx + s * 0.1, cy, cx - s * 0.4, cy + s * 0.5, 2.8, c);
            push_line(out, cx + s * 0.05, cy - s * 0.5, cx + s * 0.55, cy, 2.8, c);
            push_line(out, cx + s * 0.55, cy, cx + s * 0.05, cy + s * 0.5, 2.8, c);
        }
        HudElementId::Pause => {
            push_rect(out, cx - s * 0.45, cy - s * 0.55, s * 0.32, s * 1.1, c);
            push_rect(out, cx + s * 0.13, cy - s * 0.55, s * 0.32, s * 1.1, c);
        }
        HudElementId::Killstreak => {
            // UAV radar sweep icon
            push_ring_2d(out, cx, cy, s * 0.78, 2.0, 14, c);
            push_ring_2d(out, cx, cy, s * 0.38, 1.8, 10, c);
            push_line(out, cx, cy, cx + s * 0.56, cy - s * 0.56, 2.4, c);
        }
        HudElementId::Joystick => {}
    }
}

fn draw_toggle_row(out: &mut Vec<Vert2D>, r: Rect, label: &str, value: &str, ts: f32) {
    push_rect(out, r.x, r.y, r.w, r.h, [0.09, 0.11, 0.13, 0.85]);
    push_rect_outline(out, r, 1.8, [0.46, 0.52, 0.54, 0.65]);
    push_text(out, label, r.x + 18.0, r.cy() - 3.5 * ts * 0.72, ts * 0.72, [0.92, 0.94, 0.90, 0.95]);
    let vw = text_width(value, ts * 0.76);
    push_text(out, value, r.x + r.w - vw - 22.0, r.cy() - 3.5 * ts * 0.76, ts * 0.76, [0.96, 0.78, 0.28, 1.0]);
}

fn draw_info_row(out: &mut Vec<Vert2D>, r: Rect, label: &str, value: &str, ts: f32) {
    push_rect(out, r.x, r.y, r.w, r.h, [0.07, 0.08, 0.10, 0.65]);
    push_text(out, label, r.x + 18.0, r.cy() - 3.5 * ts * 0.68, ts * 0.68, [0.76, 0.80, 0.78, 0.85]);
    let vw = text_width(value, ts * 0.68);
    push_text(out, value, r.x + r.w - vw - 22.0, r.cy() - 3.5 * ts * 0.68, ts * 0.68, [0.72, 0.88, 0.74, 0.9]);
}

fn draw_slider_row(out: &mut Vec<Vert2D>, r: Rect, label: &str, norm: f32, ts: f32) {
    push_rect(out, r.x, r.y, r.w, r.h, [0.09, 0.11, 0.13, 0.85]);
    push_text(out, label, r.x + 18.0, r.cy() - 3.5 * ts * 0.70, ts * 0.70, [0.92, 0.94, 0.90, 0.95]);
    let sx = r.x + r.w * 0.42;
    let sw = r.w * 0.54;
    let sy = r.cy() - 5.0;
    push_rect(out, sx, sy, sw, 10.0, [0.20, 0.22, 0.24, 0.95]);
    push_rect(out, sx, sy, sw * clamp(norm, 0.0, 1.0), 10.0, [0.94, 0.74, 0.24, 0.96]);
    let knob_x = sx + sw * clamp(norm, 0.0, 1.0);
    push_disc_2d(out, knob_x, r.cy(), 11.0, 10, [0.98, 0.98, 0.96, 1.0]);
}

fn draw_inline_bar(out: &mut Vec<Vert2D>, r: Rect, label: &str, norm: f32, ts: f32) {
    push_rect(out, r.x, r.y, r.w, r.h, [0.16, 0.18, 0.20, 0.92]);
    push_rect(out, r.x, r.y, r.w * clamp(norm, 0.0, 1.0), r.h, [0.94, 0.74, 0.24, 0.85]);
    push_rect_outline(out, r, 1.5, [0.76, 0.80, 0.80, 0.72]);
    push_text_centered(out, &format!("{} {:.0}%", label, norm * 100.0), r.cx(), r.cy() - 3.5 * ts, ts, [0.98, 0.98, 0.94, 1.0]);
}

fn push_progress_panel(
    out: &mut Vec<Vert2D>,
    cx: f32,
    y: f32,
    u: f32,
    label: &str,
    pct: f32,
    accent: [f32; 3],
) {
    let p = clamp(pct, 0.0, 1.0);
    let fs = (u * 0.030).clamp(1.7, 2.8);
    let bh = u * 0.78;
    let bw = (text_width(label, fs) + 44.0).max(u * 3.4).min(u * 7.6);
    let x = cx - bw * 0.5;
    push_rect(out, x, y, bw, bh, [0.045, 0.060, 0.070, 0.80]);
    push_rect_outline(out, Rect::new(x, y, bw, bh), 2.0, [0.82, 0.86, 0.82, 0.68]);
    push_rect(out, x, y, 4.0, bh, [accent[0], accent[1], accent[2], 0.96]);
    push_text_centered(out, label, cx, y + u * 0.10, fs, [0.96, 0.98, 0.94, 1.0]);
    let bx = x + 14.0;
    let by = y + u * 0.50;
    let bwid = (bw - 28.0).max(20.0);
    let bhei = u * 0.13;
    push_rect(out, bx, by, bwid, bhei, [0.14, 0.16, 0.16, 0.92]);
    if p > 0.0 {
        push_rect(out, bx, by, (bwid * p).max(2.0), bhei, [accent[0], accent[1], accent[2], 0.98]);
    }
    push_rect_outline(out, Rect::new(bx, by, bwid, bhei), 1.2, [0.72, 0.78, 0.74, 0.65]);
}

fn push_rect(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
    out.extend_from_slice(&[
        Vert2D { pos: [x, y], col },
        Vert2D { pos: [x + w, y], col },
        Vert2D { pos: [x + w, y + h], col },
        Vert2D { pos: [x, y], col },
        Vert2D { pos: [x + w, y + h], col },
        Vert2D { pos: [x, y + h], col },
    ]);
}

fn push_grad_rect_2d(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, top: [f32; 4], bot: [f32; 4]) {
    out.extend_from_slice(&[
        Vert2D { pos: [x, y], col: top },
        Vert2D { pos: [x + w, y], col: top },
        Vert2D { pos: [x + w, y + h], col: bot },
        Vert2D { pos: [x, y], col: top },
        Vert2D { pos: [x + w, y + h], col: bot },
        Vert2D { pos: [x, y + h], col: bot },
    ]);
}

fn push_grad_rect_h_2d(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, left: [f32; 4], right: [f32; 4]) {
    out.extend_from_slice(&[
        Vert2D { pos: [x, y], col: left },
        Vert2D { pos: [x + w, y], col: right },
        Vert2D { pos: [x + w, y + h], col: right },
        Vert2D { pos: [x, y], col: left },
        Vert2D { pos: [x + w, y + h], col: right },
        Vert2D { pos: [x, y + h], col: left },
    ]);
}

fn push_rect_outline(out: &mut Vec<Vert2D>, r: Rect, t: f32, col: [f32; 4]) {
    push_rect(out, r.x, r.y, r.w, t, col);
    push_rect(out, r.x, r.y + r.h - t, r.w, t, col);
    push_rect(out, r.x, r.y, t, r.h, col);
    push_rect(out, r.x + r.w - t, r.y, t, r.h, col);
}

fn push_disc_2d(out: &mut Vec<Vert2D>, cx: f32, cy: f32, r: f32, segs: usize, col: [f32; 4]) {
    let step = std::f32::consts::TAU / segs as f32;
    for i in 0..segs {
        let a0 = i as f32 * step;
        let a1 = (i + 1) as f32 * step;
        out.push(Vert2D { pos: [cx, cy], col });
        out.push(Vert2D { pos: [cx + a0.cos() * r, cy + a0.sin() * r], col });
        out.push(Vert2D { pos: [cx + a1.cos() * r, cy + a1.sin() * r], col });
    }
}

fn push_ring_2d(out: &mut Vec<Vert2D>, cx: f32, cy: f32, r: f32, t: f32, segs: usize, col: [f32; 4]) {
    let (r0, r1) = (r - t * 0.5, r + t * 0.5);
    let step = std::f32::consts::TAU / segs as f32;
    for i in 0..segs {
        let (s0, c0) = (i as f32 * step).sin_cos();
        let (s1, c1) = ((i + 1) as f32 * step).sin_cos();
        let p0 = Vert2D { pos: [cx + c0 * r0, cy + s0 * r0], col };
        let p1 = Vert2D { pos: [cx + c0 * r1, cy + s0 * r1], col };
        let p2 = Vert2D { pos: [cx + c1 * r1, cy + s1 * r1], col };
        let p3 = Vert2D { pos: [cx + c1 * r0, cy + s1 * r0], col };
        out.extend_from_slice(&[p0, p1, p2, p0, p2, p3]);
    }
}

fn push_diamond(out: &mut Vec<Vert2D>, cx: f32, cy: f32, r: f32, col: [f32; 4]) {
    let t = Vert2D { pos: [cx, cy - r], col };
    let rt = Vert2D { pos: [cx + r, cy], col };
    let b = Vert2D { pos: [cx, cy + r], col };
    let l = Vert2D { pos: [cx - r, cy], col };
    out.extend_from_slice(&[t, rt, b, t, b, l]);
}

fn push_line(out: &mut Vec<Vert2D>, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, col: [f32; 4]) {
    let d = Vec2::new(x1 - x0, y1 - y0).normalize_or_zero();
    let p = Vec2::new(-d.y, d.x) * (w * 0.5);
    out.extend_from_slice(&[
        Vert2D { pos: [x0 - p.x, y0 - p.y], col },
        Vert2D { pos: [x0 + p.x, y0 + p.y], col },
        Vert2D { pos: [x1 + p.x, y1 + p.y], col },
        Vert2D { pos: [x0 - p.x, y0 - p.y], col },
        Vert2D { pos: [x1 + p.x, y1 + p.y], col },
        Vert2D { pos: [x1 - p.x, y1 - p.y], col },
    ]);
}

fn push_hitmarker_x(out: &mut Vec<Vert2D>, cx: f32, cy: f32, inner: f32, outer: f32, thick: f32, col: [f32; 4]) {
    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0f32, 1.0] {
            let d = Vec2::new(sx, sy).normalize_or_zero();
            push_line(out, cx + d.x * inner, cy + d.y * inner, cx + d.x * outer, cy + d.y * outer, thick, col);
        }
    }
}

fn push_menu_btn(out: &mut Vec<Vert2D>, r: Rect, label: &str, scale: f32, primary: bool) {
    let bg = if primary { [0.84, 0.64, 0.18, 0.88] } else { [0.09, 0.11, 0.13, 0.82] };
    let border = if primary { [1.0, 0.90, 0.54, 1.0] } else { [0.58, 0.64, 0.66, 0.72] };
    let tc = if primary { [0.06, 0.06, 0.06, 1.0] } else { [0.96, 0.97, 0.94, 1.0] };
    push_rect(out, r.x, r.y, r.w, r.h, bg);
    push_rect_outline(out, r, 2.0, border);
    push_text_centered(out, label, r.cx(), r.cy() - 3.5 * scale, scale, tc);
}

fn push_text(out: &mut Vec<Vert2D>, text: &str, mut x: f32, y: f32, scale: f32, col: [f32; 4]) {
    for ch in text.chars() {
        let rows = glyph(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    push_rect(out, x + rx as f32 * scale, y + ry as f32 * scale, scale + 0.3, scale + 0.3, col);
                }
            }
        }
        x += 6.0 * scale;
    }
}

fn push_text_centered(out: &mut Vec<Vert2D>, text: &str, cx: f32, y: f32, scale: f32, col: [f32; 4]) {
    let w = text_width(text, scale);
    push_text(out, text, cx - w * 0.5, y, scale, col);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression test for the PowerVR GE8300 black-screen bug: GLES requires
    /// shared uniforms/varyings to carry identical precision qualifiers in the
    /// vertex and fragment stages. The vertex default is highp while the
    /// fragment shader defaults to mediump (`precision mediump float;`), so
    /// omitting an explicit qualifier on `uUnlit` / `uCamPos` made
    /// glLinkProgram fail with "unmatched precision qualifier" on strict
    /// drivers, leaving v2.0.0-v2.0.3 on a black screen.
    #[test]
    fn shader_stages_declare_matching_precision_for_shared_symbols() {
        for sym in [
            "uUnlit",
            "uCamPos",
            "vWorldPos",
            "vNorm",
            "vUv",
            "vCol",
            "vFog",
        ] {
            let vs_ok = VS_3D.contains(&format!("mediump float {}", sym))
                || VS_3D.contains(&format!("mediump vec3 {}", sym))
                || VS_3D.contains(&format!("mediump vec2 {}", sym))
                || VS_3D.contains(&format!("mediump vec4 {}", sym));
            let fs_ok = FS_3D.contains(&format!("mediump float {}", sym))
                || FS_3D.contains(&format!("mediump vec3 {}", sym))
                || FS_3D.contains(&format!("mediump vec2 {}", sym))
                || FS_3D.contains(&format!("mediump vec4 {}", sym));
            assert!(vs_ok, "VS_3D missing explicit mediump declaration for {sym}");
            assert!(fs_ok, "FS_3D missing explicit mediump declaration for {sym}");
        }
        assert!(!VS_3D.contains("uniform float uUnlit"));
        assert!(!FS_3D.contains("uniform float uUnlit"));
        assert!(VS_2D.contains("varying mediump vec4 vCol;"));
        assert!(FS_2D.contains("varying mediump vec4 vCol;"));
    }
}
