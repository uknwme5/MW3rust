//! Hardware-accelerated OpenGL ES 2.0 renderer loaded dynamically via `dlopen`
//! (`libGLESv2.so`). Zero NDK headers and zero external Rust crates required.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;

use crate::ai::Bot;
use crate::app::{Game, HudLayout, Rect, Screen};
use crate::ballistics::{ProjectileKind, WeaponKind};
use crate::font::{glyph, text_width};
use crate::map::{ARENA_HALF_X, ARENA_HALF_Z, Map};
use crate::math::{clamp, lerp, yaw_pitch_forward, Aabb, Mat4, Vec2, Vec3};
use crate::textures::{generate_all, TEX_COUNT, TEX_SIZE};

// ---------------------------------------------------------------------------
// GLES 2.0 types & constants
// ---------------------------------------------------------------------------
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
const GL_NEAREST: GLint = 0x2600;
const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
const GL_REPEAT: GLint = 0x2901;
const GL_TEXTURE0: GLenum = 0x84C0;
const GL_ARRAY_BUFFER: GLenum = 0x8892;
const GL_STATIC_DRAW: GLenum = 0x88E4;
const GL_DYNAMIC_DRAW: GLenum = 0x88E8;
const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
const GL_VERTEX_SHADER: GLenum = 0x8B31;
const GL_COMPILE_STATUS: GLenum = 0x8B81;
const GL_LINK_STATUS: GLenum = 0x8B82;

const RTLD_LAZY: c_int = 1;

extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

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
    glDeleteShader: unsafe extern "C" fn(GLuint),
    glCreateProgram: unsafe extern "C" fn() -> GLuint,
    glAttachShader: unsafe extern "C" fn(GLuint, GLuint),
    glBindAttribLocation: unsafe extern "C" fn(GLuint, GLuint, *const GLchar),
    glLinkProgram: unsafe extern "C" fn(GLuint),
    glGetProgramiv: unsafe extern "C" fn(GLuint, GLenum, *mut GLint),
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
    glDeleteTextures: unsafe extern "C" fn(GLsizei, *const GLuint),
    glDrawArrays: unsafe extern "C" fn(GLenum, GLint, GLsizei),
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
                glDeleteShader: sym!(glDeleteShader),
                glCreateProgram: sym!(glCreateProgram),
                glAttachShader: sym!(glAttachShader),
                glBindAttribLocation: sym!(glBindAttribLocation),
                glLinkProgram: sym!(glLinkProgram),
                glGetProgramiv: sym!(glGetProgramiv),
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
                glDeleteTextures: sym!(glDeleteTextures),
                glDrawArrays: sym!(glDrawArrays),
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Vertex formats & shaders
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct Vert3D {
    pos: [f32; 3],
    norm: [f32; 3],
    uv: [f32; 2],
    col: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vert2D {
    pos: [f32; 2],
    col: [f32; 4],
}

const VS_3D: &str = r#"
attribute vec3 aPos;
attribute vec3 aNorm;
attribute vec2 aUv;
attribute vec4 aCol;

uniform mat4 uMvp;
uniform vec3 uCamPos;
uniform vec3 uLight0Pos;
uniform vec3 uLight0Col;
uniform float uLight0Int;
uniform vec3 uLight1Pos;
uniform vec3 uLight1Col;
uniform float uLight1Int;
uniform float uUnlit;

varying vec2 vUv;
varying vec4 vCol;
varying float vFog;

void main() {
    gl_Position = uMvp * vec4(aPos, 1.0);
    vUv = aUv;

    if (uUnlit > 0.5) {
        vCol = aCol;
        vFog = 0.0;
    } else {
        vec3 sunDir = normalize(vec3(0.42, 0.80, 0.42));
        float ndl = max(dot(aNorm, sunDir), 0.0);
        float hemi = 0.5 + 0.5 * aNorm.y;
        vec3 amb = mix(vec3(0.32, 0.30, 0.27), vec3(0.56, 0.60, 0.64), hemi);
        vec3 light = amb + vec3(0.95, 0.88, 0.74) * (ndl * 0.72);

        if (uLight0Int > 0.01) {
            vec3 d0 = uLight0Pos - aPos;
            float dist0 = length(d0);
            float att0 = uLight0Int / (1.0 + dist0 * dist0 * 0.42);
            light += uLight0Col * (att0 * max(dot(aNorm, d0 / max(dist0, 0.001)), 0.18));
        }
        if (uLight1Int > 0.01) {
            vec3 d1 = uLight1Pos - aPos;
            float dist1 = length(d1);
            float att1 = uLight1Int / (1.0 + dist1 * dist1 * 0.42);
            light += uLight1Col * (att1 * max(dot(aNorm, d1 / max(dist1, 0.001)), 0.18));
        }

        vCol = vec4(aCol.rgb * min(light, vec3(1.85)), aCol.a);
        float d = length(aPos - uCamPos);
        vFog = clamp((d - 16.0) / 36.0, 0.0, 0.68);
    }
}
"#;

const FS_3D: &str = r#"
precision mediump float;
varying vec2 vUv;
varying vec4 vCol;
varying float vFog;
uniform sampler2D uTex;
uniform float uUseTex;

void main() {
    vec4 t = (uUseTex > 0.5) ? texture2D(uTex, vUv) : vec4(1.0);
    vec3 rgb = t.rgb * vCol.rgb;
    vec3 fogCol = vec3(0.68, 0.70, 0.66);
    rgb = mix(rgb, fogCol, vFog);
    gl_FragColor = vec4(rgb, t.a * vCol.a);
}
"#;

const VS_2D: &str = r#"
attribute vec2 aPos;
attribute vec4 aCol;
uniform mat4 uOrtho;
varying vec4 vCol;
void main() {
    gl_Position = uOrtho * vec4(aPos, 0.0, 1.0);
    vCol = aCol;
}
"#;

const FS_2D: &str = r#"
precision mediump float;
varying vec4 vCol;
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
    u_l0_pos: GLint,
    u_l0_col: GLint,
    u_l0_int: GLint,
    u_l1_pos: GLint,
    u_l1_col: GLint,
    u_l1_int: GLint,
    u_unlit: GLint,
    u_use_tex: GLint,
    u_tex: GLint,

    prog_2d: GLuint,
    u_ortho: GLint,

    textures: [GLuint; TEX_COUNT],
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

impl Renderer {
    pub fn new(map: &Map) -> Option<Self> {
        let gl = Gl::load()?;
        unsafe {
            let prog_3d = compile_program(&gl, VS_3D, FS_3D, &[(0, "aPos"), (1, "aNorm"), (2, "aUv"), (3, "aCol")])?;
            let prog_2d = compile_program(&gl, VS_2D, FS_2D, &[(0, "aPos"), (1, "aCol")])?;

            let uloc = |p: GLuint, name: &str| {
                let c = CString::new(name).unwrap();
                (gl.glGetUniformLocation)(p, c.as_ptr())
            };

            let u_mvp = uloc(prog_3d, "uMvp");
            let u_cam_pos = uloc(prog_3d, "uCamPos");
            let u_l0_pos = uloc(prog_3d, "uLight0Pos");
            let u_l0_col = uloc(prog_3d, "uLight0Col");
            let u_l0_int = uloc(prog_3d, "uLight0Int");
            let u_l1_pos = uloc(prog_3d, "uLight1Pos");
            let u_l1_col = uloc(prog_3d, "uLight1Col");
            let u_l1_int = uloc(prog_3d, "uLight1Int");
            let u_unlit = uloc(prog_3d, "uUnlit");
            let u_use_tex = uloc(prog_3d, "uUseTex");
            let u_tex = uloc(prog_3d, "uTex");
            let u_ortho = uloc(prog_2d, "uOrtho");

            // Upload procedural RGBA textures
            let mut textures = [0u32; TEX_COUNT];
            let tex_data = generate_all();
            (gl.glGenTextures)(TEX_COUNT as GLsizei, textures.as_mut_ptr());
            for i in 0..TEX_COUNT {
                (gl.glBindTexture)(GL_TEXTURE_2D, textures[i]);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, if i == 4 { GL_NEAREST } else { GL_LINEAR });
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
                (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
                (gl.glTexImage2D)(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as GLint,
                    TEX_SIZE as GLsizei,
                    TEX_SIZE as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    tex_data[i].as_ptr() as *const c_void,
                );
            }

            let mut vbos = [0u32; 4];
            (gl.glGenBuffers)(4, vbos.as_mut_ptr());

            let mut r = Self {
                gl,
                prog_3d,
                u_mvp,
                u_cam_pos,
                u_l0_pos,
                u_l0_col,
                u_l0_int,
                u_l1_pos,
                u_l1_col,
                u_l1_int,
                u_unlit,
                u_use_tex,
                u_tex,
                prog_2d,
                u_ortho,
                textures,
                vbo_static: vbos[0],
                static_batches: Vec::new(),
                vbo_dyn: vbos[1],
                dyn_batches: Vec::new(),
                cached_geo_ver: 0,
                vbo_scratch_3d: vbos[2],
                vbo_scratch_2d: vbos[3],
                verts_3d: Vec::with_capacity(4096),
                verts_2d: Vec::with_capacity(4096),
            };

            r.rebuild_static_map(map);
            r.rebuild_dynamic_map(map);
            Some(r)
        }
    }

    fn rebuild_static_map(&mut self, map: &Map) {
        let mut by_tex: [Vec<Vert3D>; TEX_COUNT] = Default::default();

        // Ground plane covering compound arena (tex 5 = Ground)
        push_quad_up(
            &mut by_tex[5],
            Vec3::new(-ARENA_HALF_X - 8.0, 0.0, -ARENA_HALF_Z - 8.0),
            Vec3::new(ARENA_HALF_X + 8.0, 0.0, ARENA_HALF_Z + 8.0),
            0.35,
            [0.95, 0.93, 0.88, 1.0],
        );

        // Static blocks grouped by texture ID for minimal draw calls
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
            let dmg_ratio = clamp(b.hp / b.max_hp, 0.0, 1.0);
            let dark = 0.65 + 0.35 * dmg_ratio;
            let tid = (b.mat.tex_id() as usize).min(TEX_COUNT - 1);
            push_aabb_textured(
                &mut by_tex[tid],
                b.bounds,
                b.uv_scale,
                [b.tint[0] * dark, b.tint[1] * dark, b.tint[2] * dark, 1.0],
            );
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

        unsafe {
            let gl = &self.gl;
            (gl.glViewport)(0, 0, width, height);
            (gl.glClearColor)(0.58, 0.66, 0.72, 1.0);
            (gl.glClear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);

            // ---------------------------------------------------------------
            // 1. Sky dome gradient backdrop (2D fullscreen quad, depth off)
            // ---------------------------------------------------------------
            (gl.glDisable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glDisable)(GL_BLEND);
            (gl.glUseProgram)(self.prog_2d);
            let ortho = Mat4::ortho_2d(wf, hf);
            (gl.glUniformMatrix4fv)(self.u_ortho, 1, 0, ortho.0.as_ptr());

            self.verts_2d.clear();
            let horizon_y = hf * (0.54 + clamp(game.pitch * 0.45, -0.35, 0.35));
            push_grad_rect_2d(&mut self.verts_2d, 0.0, 0.0, wf, horizon_y.max(1.0), [0.24, 0.39, 0.56, 1.0], [0.76, 0.77, 0.70, 1.0]);
            push_grad_rect_2d(&mut self.verts_2d, 0.0, horizon_y, wf, hf - horizon_y + 10.0, [0.72, 0.71, 0.64, 1.0], [0.46, 0.45, 0.40, 1.0]);
            self.flush_2d();

            // ---------------------------------------------------------------
            // 2. 3D World Pass
            // ---------------------------------------------------------------
            let (cam_eye, cam_target) = game.camera_transform();
            let fov = game.current_fov_deg().to_radians();
            let proj = Mat4::perspective(fov, aspect, 0.10, 90.0);
            let view = Mat4::look_at(cam_eye, cam_target, Vec3::UP);
            let vp = proj.mul(view);

            (gl.glEnable)(GL_DEPTH_TEST);
            (gl.glEnable)(GL_CULL_FACE);
            (gl.glCullFace)(GL_BACK);
            (gl.glUseProgram)(self.prog_3d);
            (gl.glUniformMatrix4fv)(self.u_mvp, 1, 0, vp.0.as_ptr());
            (gl.glUniform3f)(self.u_cam_pos, cam_eye.x, cam_eye.y, cam_eye.z);
            (gl.glUniform1i)(self.u_tex, 0);
            (gl.glUniform1f)(self.u_unlit, 0.0);
            (gl.glUniform1f)(self.u_use_tex, 1.0);

            // Upload up to 2 strongest dynamic point lights (muzzle flash / explosions)
            let (l0, l1) = pick_two_lights(&game.flashes);
            (gl.glUniform3f)(self.u_l0_pos, l0.0.x, l0.0.y, l0.0.z);
            (gl.glUniform3f)(self.u_l0_col, l0.1[0], l0.1[1], l0.1[2]);
            (gl.glUniform1f)(self.u_l0_int, l0.2);
            (gl.glUniform3f)(self.u_l1_pos, l1.0.x, l1.0.y, l1.0.z);
            (gl.glUniform3f)(self.u_l1_col, l1.1[0], l1.1[1], l1.1[2]);
            (gl.glUniform1f)(self.u_l1_int, l1.2);

            (gl.glActiveTexture)(GL_TEXTURE0);
            bind_vert3d_layout(gl, self.vbo_static);
            for b in &self.static_batches {
                (gl.glBindTexture)(GL_TEXTURE_2D, self.textures[b.tex_id as usize]);
                (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
            }

            bind_vert3d_layout(gl, self.vbo_dyn);
            for b in &self.dyn_batches {
                (gl.glBindTexture)(GL_TEXTURE_2D, self.textures[b.tex_id as usize]);
                (gl.glDrawArrays)(GL_TRIANGLES, b.start, b.count);
            }

            // ---------------------------------------------------------------
            // 3. Dynamic Colored 3D Geometry: Bots, Rockets, Frag Grenades
            // ---------------------------------------------------------------
            (gl.glUniform1f)(self.u_use_tex, 0.0);
            self.verts_3d.clear();
            for bot in &game.bots {
                if bot.alive {
                    push_bot(&mut self.verts_3d, bot);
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
                    ProjectileKind::Frag => {
                        let mat = Mat4::translation(p.pos).mul(Mat4::rotate_x(game.time * 9.0)).mul(Mat4::rotate_z(game.time * 7.0));
                        push_box_xform(&mut self.verts_3d, mat, Vec3::ZERO, Vec3::new(0.18, 0.22, 0.18), [0.32, 0.42, 0.26, 1.0]);
                        push_box_xform(&mut self.verts_3d, mat, Vec3::new(0.0, 0.12, 0.0), Vec3::new(0.06, 0.06, 0.06), [0.95, 0.25, 0.15, 1.0]);
                    }
                    ProjectileKind::Bullet => {}
                }
            }
            self.flush_3d();

            // ---------------------------------------------------------------
            // 4. Unlit Additive/Alpha FX: Shadows, Tracers, Muzzle Flashes, Particles
            // ---------------------------------------------------------------
            (gl.glEnable)(GL_BLEND);
            (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            (gl.glDepthMask)(0);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glUniform1f)(self.u_unlit, 1.0);
            self.verts_3d.clear();

            // Grounded contact shadows under alive bots
            for bot in &game.bots {
                if bot.alive {
                    push_quad_up(
                        &mut self.verts_3d,
                        Vec3::new(bot.pos.x - 0.42, 0.02, bot.pos.z - 0.42),
                        Vec3::new(bot.pos.x + 0.42, 0.02, bot.pos.z + 0.42),
                        1.0,
                        [0.05, 0.05, 0.04, 0.36],
                    );
                }
            }

            // Bullet tracers (thin oriented ribbons)
            for tr in &game.tracers {
                let a = (tr.life / tr.max_life).clamp(0.0, 1.0);
                push_tracer(&mut self.verts_3d, tr.start, tr.end, 0.028, [tr.color[0], tr.color[1], tr.color[2], a * 0.92]);
            }

            // Enemy muzzle flash bursts
            for bot in &game.bots {
                if bot.alive && bot.muzzle_flash > 0.0 {
                    let fwd = yaw_pitch_forward(bot.yaw, bot.pitch);
                    let mp = bot.eye_pos() + fwd * 0.72 + Vec3::new(0.0, -0.14, 0.0);
                    let s = 0.22 + (bot.muzzle_flash * 1.6);
                    push_box_simple(&mut self.verts_3d, mp, Vec3::new(s, s, s), [1.0, 0.85, 0.32, 0.92]);
                }
            }

            // Debris, splinters, smoke, sparks, fireballs
            for p in &game.particles {
                let a = (p.life / p.max_life).clamp(0.0, 1.0) * p.color[3];
                push_box_simple(&mut self.verts_3d, p.pos, Vec3::new(p.size, p.size, p.size), [p.color[0], p.color[1], p.color[2], a]);
            }

            self.flush_3d();
            (gl.glDepthMask)(1);
            (gl.glDisable)(GL_BLEND);

            // ---------------------------------------------------------------
            // 5. First-Person Weapon Viewmodel (cleared depth so zero wall clipping)
            // ---------------------------------------------------------------
            if matches!(game.screen, Screen::Playing | Screen::Paused) {
                (gl.glClear)(GL_DEPTH_BUFFER_BIT);
                (gl.glEnable)(GL_DEPTH_TEST);
                (gl.glEnable)(GL_CULL_FACE);
                (gl.glUniform1f)(self.u_unlit, 0.0);
                (gl.glUniform1f)(self.u_use_tex, 0.0);
                let vm_proj = Mat4::perspective(62.0f32.to_radians(), aspect, 0.05, 10.0);
                (gl.glUniformMatrix4fv)(self.u_mvp, 1, 0, vm_proj.0.as_ptr());
                (gl.glUniform3f)(self.u_cam_pos, 0.0, 0.0, 0.0);

                self.verts_3d.clear();
                push_viewmodel(&mut self.verts_3d, game);
                self.flush_3d();

                if game.player_muzzle_flash > 0.0 {
                    (gl.glEnable)(GL_BLEND);
                    (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
                    (gl.glUniform1f)(self.u_unlit, 1.0);
                    self.verts_3d.clear();
                    let mx = lerp(0.24, 0.0, game.ads_blend);
                    let my = lerp(-0.18, -0.09, game.ads_blend);
                    let mz = -0.82;
                    let s = 0.14 + game.player_muzzle_flash * 2.2;
                    push_box_simple(&mut self.verts_3d, Vec3::new(mx, my, mz), Vec3::new(s, s * 0.7, 0.08), [1.0, 0.88, 0.36, 0.95]);
                    self.flush_3d();
                    (gl.glDisable)(GL_BLEND);
                }
            }

            // ---------------------------------------------------------------
            // 6. 2D Minimalist MW3 HUD & Screens
            // ---------------------------------------------------------------
            (gl.glDisable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glEnable)(GL_BLEND);
            (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            (gl.glUseProgram)(self.prog_2d);
            (gl.glUniformMatrix4fv)(self.u_ortho, 1, 0, ortho.0.as_ptr());

            let layout = HudLayout::compute(wf, hf);
            self.verts_2d.clear();
            match game.screen {
                Screen::Playing => self.draw_hud(game, &layout),
                Screen::Start => self.draw_start_screen(game, &layout),
                Screen::Paused => {
                    self.draw_hud(game, &layout);
                    self.draw_pause_screen(&layout);
                }
                Screen::GameOver => self.draw_game_over_screen(game, &layout),
                Screen::Credits => self.draw_credits_screen(&layout),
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
    // HUD & UI Drawing
    // -----------------------------------------------------------------------
    fn draw_hud(&mut self, game: &Game, l: &HudLayout) {
        let u = l.unit;

        // 1. Red damage vignette around screen edges when hit or low health
        let low_hp = clamp((40.0 - game.hp) / 40.0, 0.0, 1.0) * (0.5 + 0.25 * (game.time * 6.0).sin());
        let vig = clamp(game.damage_vignette * 0.72 + low_hp * 0.45, 0.0, 0.80);
        if vig > 0.01 {
            let edge = l.h * 0.22;
            let c_in = [0.78, 0.06, 0.05, 0.0];
            let c_out = [0.78, 0.06, 0.05, vig];
            push_grad_rect_2d(&mut self.verts_2d, 0.0, 0.0, l.w, edge, c_out, c_in);
            push_grad_rect_2d(&mut self.verts_2d, 0.0, l.h - edge, l.w, edge, c_in, c_out);
            let side = l.w * 0.16;
            push_grad_rect_h_2d(&mut self.verts_2d, 0.0, 0.0, side, l.h, c_out, c_in);
            push_grad_rect_h_2d(&mut self.verts_2d, l.w - side, 0.0, side, l.h, c_in, c_out);
        }

        // 2. Dynamic MW3 crosshair (shrinks tight during ADS)
        let cx = l.w * 0.5;
        let cy = l.h * 0.5;
        let spec = game.loadout.active.spec();
        let spread_px = match game.loadout.active {
            WeaponKind::Rifle => lerp(14.0, 3.5, game.ads_blend) + game.recoil_kick * 36.0 + game.move_spread * 11.0 * (1.0 - game.ads_blend),
            WeaponKind::Shotgun => lerp(28.0, 15.0, game.ads_blend) + game.recoil_kick * 40.0,
            WeaponKind::Rpg => lerp(20.0, 8.0, game.ads_blend),
        };
        let tick_len = if game.loadout.active == WeaponKind::Shotgun { 10.0 } else { 8.5 };
        let thick = 2.4;
        let ch_col = [0.88, 1.0, 0.78, lerp(0.88, 0.96, game.ads_blend)];
        push_rect(&mut self.verts_2d, cx - spread_px - tick_len, cy - thick * 0.5, tick_len, thick, ch_col);
        push_rect(&mut self.verts_2d, cx + spread_px, cy - thick * 0.5, tick_len, thick, ch_col);
        push_rect(&mut self.verts_2d, cx - thick * 0.5, cy - spread_px - tick_len, thick, tick_len, ch_col);
        push_rect(&mut self.verts_2d, cx - thick * 0.5, cy + spread_px, thick, tick_len, ch_col);
        if game.ads_blend > 0.45 {
            push_rect(&mut self.verts_2d, cx - 2.0, cy - 2.0, 4.0, 4.0, [1.0, 0.28, 0.22, 0.95]);
        }

        // 3. Hitmarker X (crisp white on hit, bright red on kill)
        if game.hitmarker_timer > 0.0 {
            let a = (game.hitmarker_timer / 0.20).clamp(0.0, 1.0);
            let col = if game.hitmarker_kill {
                [1.0, 0.18, 0.16, a]
            } else {
                [0.98, 0.98, 0.96, a]
            };
            push_hitmarker_x(&mut self.verts_2d, cx, cy, 8.0, 18.0, 2.8, col);
        }

        // 4. Reload progress bar under crosshair
        if game.loadout.is_reloading() {
            let bw = 110.0;
            let bh = 6.0;
            let p = game.loadout.reload_progress();
            push_rect(&mut self.verts_2d, cx - bw * 0.5, cy + 44.0, bw, bh, [0.08, 0.10, 0.09, 0.72]);
            push_rect(&mut self.verts_2d, cx - bw * 0.5 + 1.0, cy + 45.0, (bw - 2.0) * p, bh - 2.0, [0.58, 0.90, 0.34, 0.95]);
            let s = (u * 0.032).clamp(1.8, 3.0);
            push_text_centered(&mut self.verts_2d, "RELOADING", cx, cy + 56.0, s, [0.92, 0.96, 0.88, 0.9]);
        }

        // 5. Top-left: Wave counter, Enemies left, Score, Health Bar
        let ts = (u * 0.042).clamp(2.2, 3.8);
        let pad = u * 0.28;
        push_rect(&mut self.verts_2d, pad, pad, u * 3.8, u * 1.18, [0.06, 0.08, 0.07, 0.58]);
        push_rect(&mut self.verts_2d, pad, pad, 4.0, u * 1.18, [0.52, 0.88, 0.32, 0.95]);
        push_text(&mut self.verts_2d, &format!("WAVE {}", game.wave), pad + 12.0, pad + 8.0, ts, [0.68, 0.96, 0.42, 1.0]);
        push_text(
            &mut self.verts_2d,
            &format!("HOSTILES {}  SCORE {}", game.alive_bots_count(), game.score),
            pad + 12.0,
            pad + 8.0 + 9.5 * ts,
            ts * 0.68,
            [0.92, 0.92, 0.88, 0.92],
        );

        // Health bar inside top-left block
        let hp_pct = clamp(game.hp / game.max_hp, 0.0, 1.0);
        let hp_col = if hp_pct > 0.55 {
            [0.42, 0.88, 0.34, 0.95]
        } else if hp_pct > 0.28 {
            [0.95, 0.72, 0.18, 0.95]
        } else {
            [0.92, 0.22, 0.18, 0.95]
        };
        let hb_x = pad + 12.0;
        let hb_y = pad + u * 0.82;
        let hb_w = u * 2.85;
        let hb_h = u * 0.20;
        push_rect(&mut self.verts_2d, hb_x, hb_y, hb_w, hb_h, [0.15, 0.16, 0.15, 0.82]);
        push_rect(&mut self.verts_2d, hb_x + 2.0, hb_y + 2.0, (hb_w - 4.0) * hp_pct, hb_h - 4.0, hp_col);
        push_text(&mut self.verts_2d, &format!("{}", game.hp.ceil() as i32), hb_x + hb_w + 8.0, hb_y, ts * 0.66, [0.96, 0.96, 0.94, 0.95]);

        // 6. Top-right: Pause & Restart buttons + Killfeed below
        push_button(&mut self.verts_2d, l.btn_pause, "||", ts * 0.82, false);
        push_button(&mut self.verts_2d, l.btn_restart, "R", ts * 0.82, false);

        let kf_s = ts * 0.62;
        let mut kf_y = l.btn_pause.y + l.btn_pause.h + 12.0;
        for entry in game.killfeed.iter().rev() {
            let a = (entry.life / 1.0).clamp(0.0, 1.0);
            let tw = text_width(&entry.text, kf_s) + 16.0;
            let x = l.w - pad - tw;
            push_rect(&mut self.verts_2d, x, kf_y, tw, 11.0 * kf_s, [0.06, 0.08, 0.07, 0.56 * a]);
            let col = if entry.is_breach {
                [0.98, 0.72, 0.24, a]
            } else {
                [0.92, 0.96, 0.90, a]
            };
            push_text(&mut self.verts_2d, &entry.text, x + 8.0, kf_y + 2.0 * kf_s, kf_s, col);
            kf_y += 12.5 * kf_s;
        }

        // 7. Wave incoming banner
        if game.wave_banner_timer > 0.0 {
            let a = (game.wave_banner_timer / 0.8).clamp(0.0, 1.0);
            let bs = ts * 1.4;
            let txt = format!("WAVE {} INCOMING", game.wave);
            let bw = text_width(&txt, bs) + 40.0;
            push_rect(&mut self.verts_2d, cx - bw * 0.5, l.h * 0.16, bw, bs * 13.0, [0.05, 0.07, 0.06, 0.65 * a]);
            push_rect(&mut self.verts_2d, cx - bw * 0.5, l.h * 0.16, bw, 3.0, [0.58, 0.92, 0.34, a]);
            push_text_centered(&mut self.verts_2d, &txt, cx, l.h * 0.16 + bs * 3.0, bs, [0.96, 0.98, 0.90, a]);
        }

        // 8. Bottom-center: Weapon name, ammo counter, frag count
        let ws = game.loadout.current();
        let wep_w = u * 3.55;
        let wep_x = cx - wep_w * 0.5;
        let wep_y = l.h - u * 1.02;
        push_rect(&mut self.verts_2d, wep_x, wep_y, wep_w, u * 0.82, [0.06, 0.08, 0.07, 0.58]);
        push_text(&mut self.verts_2d, game.loadout.active.name(), wep_x + 12.0, wep_y + 7.0, ts * 0.64, [0.76, 0.96, 0.52, 1.0]);
        let ammo_col = if ws.mag == 0 {
            [0.98, 0.28, 0.22, 1.0]
        } else if ws.mag <= (spec.mag_size / 4).max(1) {
            [0.98, 0.78, 0.26, 1.0]
        } else {
            [0.96, 0.98, 0.94, 1.0]
        };
        push_text(&mut self.verts_2d, &format!("{:02}/{:03}", ws.mag, ws.reserve), wep_x + 12.0, wep_y + u * 0.38, ts * 0.92, ammo_col);
        push_text(&mut self.verts_2d, &format!("G:{}", game.loadout.frags), wep_x + wep_w - u * 0.88, wep_y + u * 0.42, ts * 0.72, [0.96, 0.78, 0.32, 1.0]);

        // 9. Left Virtual Joystick
        let jc = l.joy_center;
        let jr = l.joy_radius;
        push_ring_2d(&mut self.verts_2d, jc.x, jc.y, jr, 3.0, 28, [0.85, 0.92, 0.82, if game.joy_active { 0.55 } else { 0.28 }]);
        push_disc_2d(&mut self.verts_2d, jc.x, jc.y, jr * 0.96, 24, [0.08, 0.10, 0.09, 0.22]);
        let kx = jc.x + game.joy_knob.x * jr * 0.58;
        let ky = jc.y - game.joy_knob.y * jr * 0.58;
        push_disc_2d(&mut self.verts_2d, kx, ky, jr * 0.36, 20, [0.68, 0.92, 0.46, if game.joy_active { 0.72 } else { 0.40 }]);

        // 10. Right Combat Touch Buttons
        let bts = ts * 0.68;
        push_action_circle(&mut self.verts_2d, l.btn_fire, "FIRE", bts * 1.15, [0.92, 0.32, 0.22, 0.62]);
        push_button(&mut self.verts_2d, l.btn_ads, "ADS", bts, game.ads_blend > 0.3);
        push_button(&mut self.verts_2d, l.btn_reload, "RLD", bts, game.loadout.is_reloading());
        push_button(&mut self.verts_2d, l.btn_jump, "JMP", bts, !game.grounded);
        push_button(&mut self.verts_2d, l.btn_crouch, "CRCH", bts * 0.88, game.crouching);
        push_button(&mut self.verts_2d, l.btn_switch, "SWP", bts, false);
        push_button(&mut self.verts_2d, l.btn_frag, &format!("FRG {}", game.loadout.frags), bts * 0.82, game.loadout.frags > 0 && game.frag_throw_cd > 0.0);
    }

    fn draw_start_screen(&mut self, _game: &Game, l: &HudLayout) {
        let cx = l.w * 0.5;
        let u = l.unit;
        // Translucent dark tactical scrim letting live 3D compound flyover shine behind
        push_rect(&mut self.verts_2d, 0.0, 0.0, l.w, l.h, [0.04, 0.06, 0.05, 0.52]);
        push_rect(&mut self.verts_2d, 0.0, l.h * 0.14, l.w, 4.0, [0.56, 0.92, 0.32, 0.85]);

        let title_s = (u * 0.15).clamp(5.0, 11.0);
        push_text_centered(&mut self.verts_2d, "MW3RUST", cx, l.h * 0.21, title_s, [0.96, 0.98, 0.92, 1.0]);
        let sub_s = (u * 0.048).clamp(2.2, 4.0);
        push_text_centered(&mut self.verts_2d, "TACTICAL COMPOUND FPS", cx, l.h * 0.21 + title_s * 9.0, sub_s, [0.64, 0.94, 0.40, 0.96]);

        push_menu_button(&mut self.verts_2d, l.menu_play, "PLAY", sub_s * 1.15, true);
        push_menu_button(&mut self.verts_2d, l.menu_credits, "CREDITS", sub_s, false);

        push_text_centered(&mut self.verts_2d, "LEFT STICK: MOVE  |  DRAG RIGHT: AIM  |  FRAG/RPG BREACH WALLS", cx, l.h * 0.88, sub_s * 0.68, [0.82, 0.86, 0.80, 0.82]);
        push_text_centered(&mut self.verts_2d, "V1.0.0  @DUMXIB", cx, l.h * 0.93, sub_s * 0.64, [0.62, 0.82, 0.48, 0.86]);
    }

    fn draw_pause_screen(&mut self, l: &HudLayout) {
        let cx = l.w * 0.5;
        let ts = (l.unit * 0.055).clamp(2.5, 4.4);
        push_rect(&mut self.verts_2d, 0.0, 0.0, l.w, l.h, [0.03, 0.05, 0.04, 0.72]);
        push_text_centered(&mut self.verts_2d, "PAUSED", cx, l.h * 0.24, ts * 1.6, [0.96, 0.98, 0.92, 1.0]);
        push_menu_button(&mut self.verts_2d, l.pause_resume, "RESUME", ts, true);
        push_menu_button(&mut self.verts_2d, l.pause_restart, "RESTART", ts * 0.95, false);
        push_menu_button(&mut self.verts_2d, l.pause_menu, "MAIN MENU", ts * 0.9, false);
    }

    fn draw_game_over_screen(&mut self, game: &Game, l: &HudLayout) {
        let cx = l.w * 0.5;
        let ts = (l.unit * 0.050).clamp(2.3, 4.2);
        push_rect(&mut self.verts_2d, 0.0, 0.0, l.w, l.h, [0.12, 0.03, 0.03, 0.78]);
        push_text_centered(&mut self.verts_2d, "MIA - MISSION FAILED", cx, l.h * 0.16, ts * 1.45, [0.98, 0.34, 0.28, 1.0]);

        let pw = (l.w * 0.44).clamp(280.0, 520.0);
        let px = cx - pw * 0.5;
        let py = l.h * 0.29;
        push_rect(&mut self.verts_2d, px, py, pw, l.h * 0.28, [0.06, 0.07, 0.07, 0.76]);
        push_rect(&mut self.verts_2d, px, py, pw, 3.0, [0.92, 0.28, 0.22, 0.95]);
        let sy = py + l.h * 0.05;
        let step = l.h * 0.058;
        push_text_centered(&mut self.verts_2d, &format!("WAVE REACHED: {}", game.wave), cx, sy, ts * 0.85, [0.94, 0.94, 0.90, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("ELIMINATIONS: {}", game.kills), cx, sy + step, ts * 0.85, [0.68, 0.96, 0.44, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("BREACHES: {}", game.breaches), cx, sy + step * 2.0, ts * 0.85, [0.96, 0.76, 0.30, 1.0]);
        push_text_centered(&mut self.verts_2d, &format!("SCORE: {}", game.score), cx, sy + step * 3.0, ts * 0.92, [0.98, 0.98, 0.94, 1.0]);

        push_menu_button(&mut self.verts_2d, l.over_retry, "PLAY AGAIN", ts, true);
        push_menu_button(&mut self.verts_2d, l.over_menu, "MAIN MENU", ts * 0.9, false);
    }

    fn draw_credits_screen(&mut self, l: &HudLayout) {
        let cx = l.w * 0.5;
        let ts = (l.unit * 0.050).clamp(2.3, 4.0);
        push_rect(&mut self.verts_2d, 0.0, 0.0, l.w, l.h, [0.04, 0.06, 0.05, 0.80]);
        push_text_centered(&mut self.verts_2d, "CREDITS", cx, l.h * 0.16, ts * 1.45, [0.68, 0.96, 0.42, 1.0]);

        let pw = (l.w * 0.52).clamp(320.0, 620.0);
        let px = cx - pw * 0.5;
        let py = l.h * 0.28;
        push_rect(&mut self.verts_2d, px, py, pw, l.h * 0.38, [0.07, 0.09, 0.08, 0.78]);
        push_rect(&mut self.verts_2d, px, py, pw, 3.0, [0.56, 0.92, 0.32, 0.95]);

        push_text_centered(&mut self.verts_2d, "CREATED BY", cx, py + l.h * 0.05, ts * 0.75, [0.76, 0.82, 0.74, 0.9]);
        push_text_centered(&mut self.verts_2d, "@DUMXIB", cx, py + l.h * 0.12, ts * 1.55, [0.98, 0.98, 0.94, 1.0]);
        push_text_centered(&mut self.verts_2d, "PURE RUST + OPENGL ES + OPENSL ES", cx, py + l.h * 0.23, ts * 0.66, [0.68, 0.90, 0.48, 0.92]);
        push_text_centered(&mut self.verts_2d, "PROCEDURAL 3D GEOMETRY, TEXTURES & AUDIO", cx, py + l.h * 0.29, ts * 0.62, [0.84, 0.86, 0.80, 0.88]);

        push_menu_button(&mut self.verts_2d, l.credits_back, "BACK", ts, true);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let gl = &self.gl;
            (gl.glDeleteTextures)(TEX_COUNT as GLsizei, self.textures.as_ptr());
            let vbos = [self.vbo_static, self.vbo_dyn, self.vbo_scratch_3d, self.vbo_scratch_2d];
            (gl.glDeleteBuffers)(4, vbos.as_ptr());
            (gl.glDeleteProgram)(self.prog_3d);
            (gl.glDeleteProgram)(self.prog_2d);
        }
    }
}

// ---------------------------------------------------------------------------
// Shader & GL helpers
// ---------------------------------------------------------------------------

unsafe fn compile_shader(gl: &Gl, kind: GLenum, src: &str) -> Option<GLuint> {
    let sh = (gl.glCreateShader)(kind);
    let c = CString::new(src).ok()?;
    let ptr = c.as_ptr();
    (gl.glShaderSource)(sh, 1, &ptr, ptr::null());
    (gl.glCompileShader)(sh);
    let mut ok = 0;
    (gl.glGetShaderiv)(sh, GL_COMPILE_STATUS, &mut ok);
    if ok == 0 {
        (gl.glDeleteShader)(sh);
        return None;
    }
    Some(sh)
}

unsafe fn compile_program(gl: &Gl, vs_src: &str, fs_src: &str, attribs: &[(GLuint, &str)]) -> Option<GLuint> {
    let vs = compile_shader(gl, GL_VERTEX_SHADER, vs_src)?;
    let fs = compile_shader(gl, GL_FRAGMENT_SHADER, fs_src)?;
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
        (gl.glDeleteProgram)(prog);
        return None;
    }
    Some(prog)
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

fn pick_two_lights(flashes: &[crate::app::FlashLight]) -> ((Vec3, [f32; 3], f32), (Vec3, [f32; 3], f32)) {
    let zero = (Vec3::ZERO, [0.0; 3], 0.0);
    let mut best = [zero, zero];
    let mut scores = [0.0f32, 0.0f32];
    for f in flashes {
        let strength = f.intensity * (f.life / f.max_life).clamp(0.0, 1.0);
        if strength > scores[0] {
            scores[1] = scores[0];
            best[1] = best[0];
            scores[0] = strength;
            best[0] = (f.pos, f.color, strength);
        } else if strength > scores[1] {
            scores[1] = strength;
            best[1] = (f.pos, f.color, strength);
        }
    }
    (best[0], best[1])
}

// ---------------------------------------------------------------------------
// 3D Geometry builders
// ---------------------------------------------------------------------------

fn push_quad_up(out: &mut Vec<Vert3D>, min: Vec3, max: Vec3, uv_scale: f32, col: [f32; 4]) {
    let y = min.y;
    let u0 = min.x * uv_scale;
    let u1 = max.x * uv_scale;
    let v0 = min.z * uv_scale;
    let v1 = max.z * uv_scale;
    let n = [0.0, 1.0, 0.0];
    let a = Vert3D { pos: [min.x, y, max.z], norm: n, uv: [u0, v1], col };
    let b = Vert3D { pos: [max.x, y, max.z], norm: n, uv: [u1, v1], col };
    let c = Vert3D { pos: [max.x, y, min.z], norm: n, uv: [u1, v0], col };
    let d = Vert3D { pos: [min.x, y, min.z], norm: n, uv: [u0, v0], col };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_aabb_textured(out: &mut Vec<Vert3D>, b: Aabb, uv_s: f32, col: [f32; 4]) {
    let (x0, y0, z0) = (b.min.x, b.min.y, b.min.z);
    let (x1, y1, z1) = (b.max.x, b.max.y, b.max.z);
    let w = (x1 - x0) * uv_s;
    let h = (y1 - y0) * uv_s;
    let d = (z1 - z0) * uv_s;
    let stretch = uv_s < 0.65 && (b.mat_like_panel());

    let (uf_x, vf_y) = if stretch { (1.0, 1.0) } else { (w, h) };
    let (us_z, vs_y) = if stretch { (1.0, 1.0) } else { (d, h) };

    let push_face = |out: &mut Vec<Vert3D>, p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], n: [f32; 3], u1: f32, v1: f32| {
        let a = Vert3D { pos: p0, norm: n, uv: [0.0, v1], col };
        let b = Vert3D { pos: p1, norm: n, uv: [u1, v1], col };
        let c = Vert3D { pos: p2, norm: n, uv: [u1, 0.0], col };
        let d = Vert3D { pos: p3, norm: n, uv: [0.0, 0.0], col };
        out.extend_from_slice(&[a, b, c, a, c, d]);
    };

    // +Z (South)
    push_face(out, [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0.0, 0.0, 1.0], uf_x, vf_y);
    // -Z (North)
    push_face(out, [x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0.0, 0.0, -1.0], uf_x, vf_y);
    // +X (East)
    push_face(out, [x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1.0, 0.0, 0.0], us_z, vs_y);
    // -X (West)
    push_face(out, [x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1.0, 0.0, 0.0], us_z, vs_y);
    // +Y (Top)
    push_face(out, [x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0.0, 1.0, 0.0], w, d);
    // -Y (Bottom)
    push_face(out, [x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0.0, -1.0, 0.0], w, d);
}

trait PanelHint {
    fn mat_like_panel(&self) -> bool;
}
impl PanelHint for Aabb {
    fn mat_like_panel(&self) -> bool {
        let s = self.size();
        s.y > 1.8 && (s.x < 0.30 || s.z < 0.30)
    }
}

fn push_box_simple(out: &mut Vec<Vert3D>, center: Vec3, size: Vec3, col: [f32; 4]) {
    let b = Aabb::from_center_size(center, size);
    push_aabb_textured(out, b, 1.0, col);
}

fn push_box_xform(out: &mut Vec<Vert3D>, mat: Mat4, local_center: Vec3, size: Vec3, col: [f32; 4]) {
    let h = size * 0.5;
    let c = local_center;
    let corners = [
        Vec3::new(c.x - h.x, c.y - h.y, c.z + h.z),
        Vec3::new(c.x + h.x, c.y - h.y, c.z + h.z),
        Vec3::new(c.x + h.x, c.y + h.y, c.z + h.z),
        Vec3::new(c.x - h.x, c.y + h.y, c.z + h.z),
        Vec3::new(c.x - h.x, c.y - h.y, c.z - h.z),
        Vec3::new(c.x + h.x, c.y - h.y, c.z - h.z),
        Vec3::new(c.x + h.x, c.y + h.y, c.z - h.z),
        Vec3::new(c.x - h.x, c.y + h.y, c.z - h.z),
    ];
    let wp: Vec<[f32; 3]> = corners.iter().map(|&p| {
        let t = mat.transform_point(p);
        [t.x, t.y, t.z]
    }).collect();

    let faces = [
        ([0, 1, 2, 3], Vec3::new(0.0, 0.0, 1.0)),
        ([5, 4, 7, 6], Vec3::new(0.0, 0.0, -1.0)),
        ([1, 5, 6, 2], Vec3::new(1.0, 0.0, 0.0)),
        ([4, 0, 3, 7], Vec3::new(-1.0, 0.0, 0.0)),
        ([3, 2, 6, 7], Vec3::new(0.0, 1.0, 0.0)),
        ([4, 5, 1, 0], Vec3::new(0.0, -1.0, 0.0)),
    ];
    for (idx, n_local) in faces {
        let nw = mat.transform_dir(n_local).normalize_or_zero();
        let n = [nw.x, nw.y, nw.z];
        let a = Vert3D { pos: wp[idx[0]], norm: n, uv: [0.0, 0.0], col };
        let b = Vert3D { pos: wp[idx[1]], norm: n, uv: [1.0, 0.0], col };
        let c = Vert3D { pos: wp[idx[2]], norm: n, uv: [1.0, 1.0], col };
        let d = Vert3D { pos: wp[idx[3]], norm: n, uv: [0.0, 1.0], col };
        out.extend_from_slice(&[a, b, c, a, c, d]);
    }
}

fn push_tracer(out: &mut Vec<Vert3D>, a: Vec3, b: Vec3, half_w: f32, col: [f32; 4]) {
    let dir = (b - a).normalize_or_zero();
    let up = if dir.y.abs() > 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::UP };
    let side = dir.cross(up).normalize_or_zero() * half_w;
    let v_up = side.cross(dir).normalize_or_zero() * half_w;
    let n = [0.0, 1.0, 0.0];
    let p0 = a - side;
    let p1 = a + side;
    let p2 = b + side;
    let p3 = b - side;
    out.extend_from_slice(&[
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [p1.x, p1.y, p1.z], norm: n, uv: [1.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [p0.x, p0.y, p0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [p2.x, p2.y, p2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [p3.x, p3.y, p3.z], norm: n, uv: [0.0, 1.0], col },
    ]);
    let q0 = a - v_up;
    let q1 = a + v_up;
    let q2 = b + v_up;
    let q3 = b - v_up;
    out.extend_from_slice(&[
        Vert3D { pos: [q0.x, q0.y, q0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [q1.x, q1.y, q1.z], norm: n, uv: [1.0, 0.0], col },
        Vert3D { pos: [q2.x, q2.y, q2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [q0.x, q0.y, q0.z], norm: n, uv: [0.0, 0.0], col },
        Vert3D { pos: [q2.x, q2.y, q2.z], norm: n, uv: [1.0, 1.0], col },
        Vert3D { pos: [q3.x, q3.y, q3.z], norm: n, uv: [0.0, 1.0], col },
    ]);
}

/// Articulated tactical enemy bot rendered with crisp layered armor boxes.
fn push_bot(out: &mut Vec<Vert3D>, bot: &Bot) {
    let base = Mat4::translation(bot.pos).mul(Mat4::rotate_y(bot.yaw));
    let hit = bot.hit_flash > 0.0;
    let leg_swing = bot.walk_phase.sin() * 0.28;

    let uniform = if hit { [1.0, 0.85, 0.78, 1.0] } else { [0.22, 0.26, 0.22, 1.0] };
    let vest = if hit { [1.0, 0.55, 0.45, 1.0] } else { [0.16, 0.16, 0.15, 1.0] };
    let helmet = if hit { [1.0, 0.75, 0.65, 1.0] } else { [0.26, 0.29, 0.23, 1.0] };
    let skin = [0.68, 0.52, 0.40, 1.0];
    let accent = [0.88, 0.26, 0.20, 1.0]; // subtle enemy tactical shoulder/visor ID

    // Legs
    let l_leg = base.mul(Mat4::translation(Vec3::new(-0.14, 0.66, 0.0))).mul(Mat4::rotate_x(leg_swing));
    let r_leg = base.mul(Mat4::translation(Vec3::new(0.14, 0.66, 0.0))).mul(Mat4::rotate_x(-leg_swing));
    push_box_xform(out, l_leg, Vec3::new(0.0, -0.32, 0.0), Vec3::new(0.18, 0.64, 0.20), uniform);
    push_box_xform(out, r_leg, Vec3::new(0.0, -0.32, 0.0), Vec3::new(0.18, 0.64, 0.20), uniform);
    // Boots
    push_box_xform(out, l_leg, Vec3::new(0.0, -0.60, -0.04), Vec3::new(0.19, 0.14, 0.28), [0.11, 0.10, 0.09, 1.0]);
    push_box_xform(out, r_leg, Vec3::new(0.0, -0.60, -0.04), Vec3::new(0.19, 0.14, 0.28), [0.11, 0.10, 0.09, 1.0]);

    // Torso & armored plate carrier
    push_box_xform(out, base, Vec3::new(0.0, 1.02, 0.0), Vec3::new(0.46, 0.62, 0.26), uniform);
    push_box_xform(out, base, Vec3::new(0.0, 1.06, 0.0), Vec3::new(0.50, 0.44, 0.30), vest);
    // Red tactical shoulder patches for instant combat silhouette readability
    push_box_xform(out, base, Vec3::new(-0.29, 1.24, 0.0), Vec3::new(0.09, 0.12, 0.20), accent);
    push_box_xform(out, base, Vec3::new(0.29, 1.24, 0.0), Vec3::new(0.09, 0.12, 0.20), accent);

    // Head, tactical helmet & glowing visor strip
    push_box_xform(out, base, Vec3::new(0.0, 1.50, 0.0), Vec3::new(0.25, 0.26, 0.25), skin);
    push_box_xform(out, base, Vec3::new(0.0, 1.60, 0.01), Vec3::new(0.31, 0.18, 0.31), helmet);
    push_box_xform(out, base, Vec3::new(0.0, 1.52, -0.135), Vec3::new(0.22, 0.06, 0.04), accent);

    // Arms + Rifle aimed along bot pitch
    let gun = base.mul(Mat4::translation(Vec3::new(0.22, 1.18, -0.18))).mul(Mat4::rotate_x(bot.pitch * 0.6));
    push_box_xform(out, gun, Vec3::new(0.04, -0.02, 0.05), Vec3::new(0.13, 0.14, 0.40), uniform);
    push_box_xform(out, gun, Vec3::new(-0.02, 0.02, -0.26), Vec3::new(0.07, 0.10, 0.68), [0.14, 0.14, 0.15, 1.0]);
    push_box_xform(out, gun, Vec3::new(-0.02, -0.06, -0.22), Vec3::new(0.05, 0.14, 0.08), [0.22, 0.20, 0.16, 1.0]);
}

/// First-person 3D weapon viewmodels with ADS alignment, bob, recoil & reload tilt.
fn push_viewmodel(out: &mut Vec<Vert3D>, game: &Game) {
    let ads = game.ads_blend;
    let bob_x = game.weapon_bob.cos() * 0.012 * (1.0 - ads * 0.85);
    let bob_y = (game.weapon_bob * 2.0).sin().abs() * 0.014 * (1.0 - ads * 0.85);
    let reload_tilt = if game.loadout.is_reloading() {
        (game.loadout.reload_progress() * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    let kick_z = game.recoil_kick * 0.14;
    let kick_p = game.recoil_kick * 0.30;

    let pos = match game.loadout.active {
        WeaponKind::Rifle => Vec3::new(
            lerp(0.24, 0.0, ads) + bob_x,
            lerp(-0.22, -0.145, ads) - bob_y - reload_tilt * 0.18,
            lerp(-0.46, -0.34, ads) + kick_z,
        ),
        WeaponKind::Shotgun => Vec3::new(
            lerp(0.25, 0.0, ads) + bob_x,
            lerp(-0.24, -0.15, ads) - bob_y - reload_tilt * 0.22,
            lerp(-0.48, -0.36, ads) + kick_z,
        ),
        WeaponKind::Rpg => Vec3::new(
            lerp(0.26, 0.04, ads) + bob_x,
            lerp(-0.21, -0.12, ads) - bob_y - reload_tilt * 0.25,
            lerp(-0.42, -0.35, ads) + kick_z * 1.4,
        ),
    };

    let m = Mat4::translation(pos)
        .mul(Mat4::rotate_x(kick_p - reload_tilt * 0.55))
        .mul(Mat4::rotate_z(reload_tilt * 0.35));

    let gunmetal = [0.18, 0.19, 0.20, 1.0];
    let dark = [0.11, 0.11, 0.12, 1.0];
    let tan = [0.56, 0.49, 0.36, 1.0];
    let wood = [0.46, 0.28, 0.16, 1.0];
    let olive = [0.28, 0.33, 0.24, 1.0];

    match game.loadout.active {
        WeaponKind::Rifle => {
            // Receiver & tan upper chassis (MW3 ACR vibe)
            push_box_xform(out, m, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.075, 0.095, 0.34), tan);
            push_box_xform(out, m, Vec3::new(0.0, -0.045, 0.04), Vec3::new(0.068, 0.055, 0.24), dark);
            // Handguard & rail
            push_box_xform(out, m, Vec3::new(0.0, 0.005, -0.26), Vec3::new(0.066, 0.078, 0.24), tan);
            push_box_xform(out, m, Vec3::new(0.0, 0.050, -0.10), Vec3::new(0.036, 0.018, 0.42), gunmetal);
            // Barrel & flash hider
            push_box_xform(out, m, Vec3::new(0.0, 0.012, -0.45), Vec3::new(0.026, 0.026, 0.24), dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.012, -0.56), Vec3::new(0.034, 0.034, 0.05), gunmetal);
            // Curved magazine
            push_box_xform(out, m, Vec3::new(0.0, -0.12, -0.05), Vec3::new(0.040, 0.15, 0.075), dark);
            // Holographic sight frame + crisp red dot
            push_box_xform(out, m, Vec3::new(0.0, 0.068, 0.01), Vec3::new(0.048, 0.016, 0.085), dark);
            push_box_xform(out, m, Vec3::new(-0.024, 0.094, 0.01), Vec3::new(0.008, 0.044, 0.055), dark);
            push_box_xform(out, m, Vec3::new(0.024, 0.094, 0.01), Vec3::new(0.008, 0.044, 0.055), dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.114, 0.01), Vec3::new(0.056, 0.008, 0.055), dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.094, -0.005), Vec3::new(0.008, 0.008, 0.008), [1.0, 0.18, 0.14, 1.0]);
            // Foregrip
            push_box_xform(out, m, Vec3::new(0.0, -0.07, -0.26), Vec3::new(0.036, 0.095, 0.045), dark);
        }
        WeaponKind::Shotgun => {
            // Chunky receiver
            push_box_xform(out, m, Vec3::new(0.0, 0.0, 0.02), Vec3::new(0.084, 0.105, 0.30), gunmetal);
            // Ribbed barrel + tube magazine
            push_box_xform(out, m, Vec3::new(0.0, 0.032, -0.34), Vec3::new(0.044, 0.044, 0.48), dark);
            push_box_xform(out, m, Vec3::new(0.0, -0.020, -0.30), Vec3::new(0.038, 0.038, 0.42), gunmetal);
            // Animated wooden pump slide
            let pump_back = (game.pump_anim * std::f32::consts::PI).sin() * 0.11;
            push_box_xform(out, m, Vec3::new(0.0, -0.024, -0.27 + pump_back), Vec3::new(0.072, 0.068, 0.17), wood);
            // Front bead sight
            push_box_xform(out, m, Vec3::new(0.0, 0.062, -0.55), Vec3::new(0.014, 0.020, 0.014), [0.98, 0.84, 0.32, 1.0]);
        }
        WeaponKind::Rpg => {
            // Main olive steel tube
            push_box_xform(out, m, Vec3::new(0.0, 0.0, -0.10), Vec3::new(0.095, 0.095, 0.72), olive);
            // Wooden heat shield
            push_box_xform(out, m, Vec3::new(0.0, 0.0, -0.02), Vec3::new(0.112, 0.112, 0.24), wood);
            // Grip
            push_box_xform(out, m, Vec3::new(0.0, -0.09, -0.16), Vec3::new(0.042, 0.12, 0.055), wood);
            // Iron sight leaf
            push_box_xform(out, m, Vec3::new(-0.04, 0.088, -0.38), Vec3::new(0.014, 0.07, 0.02), dark);
            // Conical RPG warhead only visible when loaded!
            if game.loadout.current().mag > 0 {
                push_box_xform(out, m, Vec3::new(0.0, 0.0, -0.54), Vec3::new(0.135, 0.135, 0.18), [0.34, 0.40, 0.26, 1.0]);
                push_box_xform(out, m, Vec3::new(0.0, 0.0, -0.66), Vec3::new(0.085, 0.085, 0.12), [0.90, 0.56, 0.16, 1.0]);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2D UI primitives
// ---------------------------------------------------------------------------

fn push_rect(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
    let a = Vert2D { pos: [x, y], col };
    let b = Vert2D { pos: [x + w, y], col };
    let c = Vert2D { pos: [x + w, y + h], col };
    let d = Vert2D { pos: [x, y + h], col };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_grad_rect_2d(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, top: [f32; 4], bot: [f32; 4]) {
    let a = Vert2D { pos: [x, y], col: top };
    let b = Vert2D { pos: [x + w, y], col: top };
    let c = Vert2D { pos: [x + w, y + h], col: bot };
    let d = Vert2D { pos: [x, y + h], col: bot };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_grad_rect_h_2d(out: &mut Vec<Vert2D>, x: f32, y: f32, w: f32, h: f32, left: [f32; 4], right: [f32; 4]) {
    let a = Vert2D { pos: [x, y], col: left };
    let b = Vert2D { pos: [x + w, y], col: right };
    let c = Vert2D { pos: [x + w, y + h], col: right };
    let d = Vert2D { pos: [x, y + h], col: left };
    out.extend_from_slice(&[a, b, c, a, c, d]);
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
    let r0 = r - t * 0.5;
    let r1 = r + t * 0.5;
    let step = std::f32::consts::TAU / segs as f32;
    for i in 0..segs {
        let a0 = i as f32 * step;
        let a1 = (i + 1) as f32 * step;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let p0 = Vert2D { pos: [cx + c0 * r0, cy + s0 * r0], col };
        let p1 = Vert2D { pos: [cx + c0 * r1, cy + s0 * r1], col };
        let p2 = Vert2D { pos: [cx + c1 * r1, cy + s1 * r1], col };
        let p3 = Vert2D { pos: [cx + c1 * r0, cy + s1 * r0], col };
        out.extend_from_slice(&[p0, p1, p2, p0, p2, p3]);
    }
}

fn push_hitmarker_x(out: &mut Vec<Vert2D>, cx: f32, cy: f32, inner: f32, outer: f32, thick: f32, col: [f32; 4]) {
    let hw = thick * 0.5;
    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0f32, 1.0] {
            let d = Vec2::new(sx, sy).normalize_or_zero();
            let p = Vec2::new(-d.y, d.x) * hw;
            let a = Vec2::new(cx, cy) + d * inner;
            let b = Vec2::new(cx, cy) + d * outer;
            out.extend_from_slice(&[
                Vert2D { pos: [a.x - p.x, a.y - p.y], col },
                Vert2D { pos: [a.x + p.x, a.y + p.y], col },
                Vert2D { pos: [b.x + p.x, b.y + p.y], col },
                Vert2D { pos: [a.x - p.x, a.y - p.y], col },
                Vert2D { pos: [b.x + p.x, b.y + p.y], col },
                Vert2D { pos: [b.x - p.x, b.y - p.y], col },
            ]);
        }
    }
}

fn push_button(out: &mut Vec<Vert2D>, r: Rect, label: &str, scale: f32, active: bool) {
    let bg = if active {
        [0.44, 0.78, 0.28, 0.58]
    } else {
        [0.08, 0.10, 0.09, 0.44]
    };
    let border = if active {
        [0.72, 0.98, 0.46, 0.95]
    } else {
        [0.82, 0.88, 0.80, 0.48]
    };
    push_rect(out, r.x, r.y, r.w, r.h, bg);
    push_rect_outline(out, r, 2.0, border);
    push_text_centered(out, label, r.cx(), r.cy() - 3.5 * scale, scale, [0.96, 0.98, 0.94, 0.95]);
}

fn push_action_circle(out: &mut Vec<Vert2D>, r: Rect, label: &str, scale: f32, col: [f32; 4]) {
    let rad = r.w.min(r.h) * 0.5;
    push_disc_2d(out, r.cx(), r.cy(), rad, 24, col);
    push_ring_2d(out, r.cx(), r.cy(), rad, 3.0, 24, [1.0, 0.80, 0.70, 0.88]);
    push_text_centered(out, label, r.cx(), r.cy() - 3.5 * scale, scale, [1.0, 0.98, 0.96, 0.98]);
}

fn push_menu_button(out: &mut Vec<Vert2D>, r: Rect, label: &str, scale: f32, primary: bool) {
    let bg = if primary {
        [0.36, 0.68, 0.22, 0.88]
    } else {
        [0.10, 0.13, 0.11, 0.78]
    };
    let border = if primary {
        [0.72, 0.98, 0.48, 1.0]
    } else {
        [0.62, 0.70, 0.60, 0.80]
    };
    push_rect(out, r.x, r.y, r.w, r.h, bg);
    push_rect_outline(out, r, 2.5, border);
    push_text_centered(out, label, r.cx(), r.cy() - 3.5 * scale, scale, [0.98, 0.99, 0.96, 1.0]);
}

fn push_text(out: &mut Vec<Vert2D>, text: &str, mut x: f32, y: f32, scale: f32, col: [f32; 4]) {
    for ch in text.chars() {
        let rows = glyph(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    push_rect(
                        out,
                        x + rx as f32 * scale,
                        y + ry as f32 * scale,
                        scale + 0.35,
                        scale + 0.35,
                        col,
                    );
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
