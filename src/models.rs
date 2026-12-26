//! Real 3D model loading pipeline (`.obj` / `.mtl`) via `tobj`.
//!
//! This replaces the "stacked boxes in Rust code" approach banned by the
//! MW3rust real-models directive. The loader is dependency-light (only `tobj`)
//! and works identically on the host and on Android ARM64:
//!   * Host:  loads `.obj` + `.mtl` from `assets/models/` at runtime.
//!   * Android: loads the same files from the APK `assets/` via the
//!     NativeActivity asset manager, or from `include_bytes!()`-embedded
//!     compact meshes for tiny parts.
//!
//! Real MW3-style `.glb`/`.obj` assets are NOT bundled here (see
//! `assets/models/ASSETS.md`). Until the user drops them in, the renderer
//! keeps its procedural soldier/viewmodel geometry as a fallback — nothing is
//! faked with cubes, and nothing silently falls back to blocky meshes.

use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, Cursor};
use std::path::Path;

use crate::geometry::Vert3D;
use crate::math::{Mat4, Vec3};

/// A loaded model: one or more sub-meshes, each with its own material.
#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    pub meshes: Vec<ModelMesh>,
    pub materials: Vec<ModelMaterial>,
}

/// One drawable sub-mesh (one material / texture set).
#[derive(Clone, Debug)]
pub struct ModelMesh {
    /// Object-space vertices (positions, normals, UVs, vertex colour baked
    /// from the material diffuse so the model shows up even without textures).
    pub verts: Vec<Vert3D>,
    /// Triangle indices into `verts` (tobj triangulates + single-indexes).
    pub indices: Vec<u32>,
    pub material_id: Option<usize>,
}

/// Material properties parsed from a `.mtl` file.
#[derive(Clone, Debug)]
pub struct ModelMaterial {
    pub name: String,
    pub diffuse: [f32; 3],    // Kd  (albedo)
    pub specular: [f32; 3],   // Ks  (specular colour)
    pub roughness: f32,       // 0.0 polished metal .. 1.0 rough fabric
    pub metallic: f32,        // 0.0 dielectric (fabric/plastic) .. 1.0 metal
    pub diffuse_tex: Option<String>,  // map_Kd
    pub normal_tex: Option<String>,   // map_Bump / map_bump / bump
}

#[derive(Debug)]
pub enum ModelError {
    Io(String),
    Obj(String),
    Mtl(String),
}

/// Load a model from an in-memory `.obj` byte buffer plus optional in-memory
/// `.mtl` byte buffers keyed by the filename the `.obj` references.
///
/// This is the path used for `include_bytes!()`-embedded compact meshes and for
/// Android assets read into RAM before being handed to the loader.
pub fn load_obj_from_bytes(
    obj_name: &str,
    obj_bytes: &[u8],
    mtl_bytes: Option<&[(String, Vec<u8>)]>,
) -> Result<Model, ModelError> {
    let mtl_map: HashMap<String, Vec<u8>> = mtl_bytes
        .map(|pairs| pairs.iter().cloned().collect())
        .unwrap_or_default();

    let opts = tobj::LoadOptions {
        single_index: true,
        triangulate: true,
        ..Default::default()
    };

    let (tobj_models, materials_result) = tobj::load_obj_buf(
        &mut BufReader::new(Cursor::new(obj_bytes)),
        &opts,
        |mat_path: &Path| -> tobj::MTLLoadResult {
            let fname = mat_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            match mtl_map.get(fname) {
                Some(data) => {
                    let mut r = BufReader::new(Cursor::new(data.clone()));
                    tobj::load_mtl_buf(&mut r).map_err(|_e| tobj::LoadError::GenericFailure)
                }
                None => Err(tobj::LoadError::OpenFileFailed),
            }
        },
    )
    .map_err(|e| ModelError::Obj(format!("{obj_name}: {e}")))?;
    let tobj_materials = materials_result.map_err(|e| ModelError::Obj(format!("{obj_name}: {e}")))?;

    // Always keep at least one default material so missing/invalid material_id
    // references fall back to a grey instead of panicking.
    let mut materials: Vec<ModelMaterial> =
        tobj_materials.iter().map(mtl_to_model_material).collect();
    if materials.is_empty() {
        materials.push(default_material());
    }

    let mut meshes = Vec::new();
    for tm in &tobj_models {
        let mesh = &tm.mesh;
        let pos = &mesh.positions;
        let norm = &mesh.normals;
        let uv = &mesh.texcoords;
        let mat_id = mesh.material_id;

        let diffuse = materials
            .get(mat_id.unwrap_or(0).min(materials.len() - 1))
            .map(|m| m.diffuse)
            .unwrap_or([0.7, 0.7, 0.7]);

        let mut verts = Vec::new();
        let vertex_count = pos.len() / 3;
        for i in 0..vertex_count {
            let px = pos[i * 3];
            let py = pos[i * 3 + 1];
            let pz = pos[i * 3 + 2];
            let nx = if norm.len() > i * 3 { norm[i * 3] } else { 0.0 };
            let ny = if norm.len() > i * 3 + 1 { norm[i * 3 + 1] } else { 0.0 };
            let nz = if norm.len() > i * 3 + 2 { norm[i * 3 + 2] } else { 1.0 };
            let u = if uv.len() > i * 2 { uv[i * 2] } else { 0.0 };
            let v = if uv.len() > i * 2 + 1 { uv[i * 2 + 1] } else { 0.0 };
            let n_len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
            verts.push(Vert3D {
                pos: [px, py, pz],
                norm: [nx / n_len, ny / n_len, nz / n_len],
                uv: [u, 1.0 - v], // flip V: .obj is top-down, GL is bottom-up
                col: [diffuse[0], diffuse[1], diffuse[2], 1.0],
            });
        }

        // tobj returns an INDEXED mesh, but the renderer draws with
        // glDrawArrays. Expand to a plain triangle list (also fixes winding).
        let has_normals = norm.len() >= vertex_count * 3;
        let (verts, indices) = expand_indexed_triangles(&verts, &mesh.indices, has_normals);

        meshes.push(ModelMesh {
            verts,
            indices,
            material_id: mat_id,
        });
    }

    let meshes = merge_meshes_by_material(meshes);

    Ok(Model {
        name: obj_name.to_string(),
        meshes,
        materials,
    })
}

/// Expand an indexed triangle mesh into a flat triangle list (`indices` becomes
/// `0..n`). Each triangle is oriented so its geometric normal agrees with the
/// averaged vertex normals (counter-clockwise = front face), and degenerate
/// triangles are dropped. When the OBJ has no normals, flat normals are used.
fn expand_indexed_triangles(
    src: &[Vert3D],
    indices: &[u32],
    has_normals: bool,
) -> (Vec<Vert3D>, Vec<u32>) {
    let mut out: Vec<Vert3D> = Vec::with_capacity(indices.len());
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= src.len() || i1 >= src.len() || i2 >= src.len() {
            continue;
        }
        let mut a = src[i0];
        let mut b = src[i1];
        let mut c = src[i2];
        let e1 = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1], b.pos[2] - a.pos[2]];
        let e2 = [c.pos[0] - a.pos[0], c.pos[1] - a.pos[1], c.pos[2] - a.pos[2]];
        let g = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let g_len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
        if g_len < 1e-9 {
            continue;
        }
        if has_normals {
            let n = [
                a.norm[0] + b.norm[0] + c.norm[0],
                a.norm[1] + b.norm[1] + c.norm[1],
                a.norm[2] + b.norm[2] + c.norm[2],
            ];
            if g[0] * n[0] + g[1] * n[1] + g[2] * n[2] < 0.0 {
                std::mem::swap(&mut b, &mut c);
            }
        } else {
            let fnorm = [g[0] / g_len, g[1] / g_len, g[2] / g_len];
            a.norm = fnorm;
            b.norm = fnorm;
            c.norm = fnorm;
        }
        out.push(a);
        out.push(b);
        out.push(c);
    }
    let idx: Vec<u32> = (0..out.len() as u32).collect();
    (out, idx)
}

/// Merge sub-meshes that share a material so each model needs only one draw
/// call (and one buffer upload) per material instead of one per `usemtl` run.
fn merge_meshes_by_material(meshes: Vec<ModelMesh>) -> Vec<ModelMesh> {
    let mut merged: Vec<ModelMesh> = Vec::new();
    for m in meshes {
        if let Some(existing) = merged.iter_mut().find(|e| e.material_id == m.material_id) {
            let base = existing.verts.len() as u32;
            existing.verts.extend(m.verts);
            existing.indices.extend(m.indices.iter().map(|&i| i + base));
        } else {
            merged.push(m);
        }
    }
    merged
}

/// Load a model from `.obj` + `.mtl` files on disk (host dev / Android assets
/// extracted to a directory).
pub fn load_obj_from_path(obj_path: &Path) -> Result<Model, ModelError> {
    let obj_name = obj_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("model")
        .to_string();
    let obj_bytes = fs::read(obj_path).map_err(|e| ModelError::Io(format!("{e}")))?;

    // Look for a sidecar .mtl next to the .obj.
    let mtl_path = obj_path.with_extension("mtl");
    let mtl_bytes: Option<Vec<(String, Vec<u8>)>> =
        if mtl_path.exists() {
            let data = fs::read(&mtl_path).map_err(|e| ModelError::Io(format!("{e}")))?;
            let fname = mtl_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            Some(vec![(fname, data)])
        } else {
            None
        };

    let mtl_ref = mtl_bytes.as_deref();
    load_obj_from_bytes(&obj_name, &obj_bytes, mtl_ref)
}

/// Convert a `tobj::Material` into our `ModelMaterial`, deriving a roughness /
/// metallic split so matte fabric and metal guns shade differently.
pub fn mtl_to_model_material(m: &tobj::Material) -> ModelMaterial {
    let diffuse = m.diffuse.unwrap_or([0.7, 0.7, 0.7]);
    let specular = m.specular.unwrap_or([0.0, 0.0, 0.0]);

    // Metallic estimate: strong white specular + dark diffuse => metal.
    let spec_avg = (specular[0] + specular[1] + specular[2]) / 3.0;
    let diff_avg = (diffuse[0] + diffuse[1] + diffuse[2]) / 3.0;
    let metallic = (spec_avg - diff_avg * 0.3).clamp(0.0, 1.0);

    // Roughness: weak specular => rough (matte fabric); sharp strong specular => smooth metal.
    let roughness = (1.0 - spec_avg.clamp(0.0, 1.0) * 1.5).clamp(0.05, 1.0);

    ModelMaterial {
        name: m.name.clone(),
        diffuse,
        specular,
        roughness,
        metallic,
        diffuse_tex: m.diffuse_texture.clone(),
        normal_tex: m.normal_texture.clone(),
    }
}

/// A decoded RGBA8 texture bundled with the 3D assets.
#[derive(Clone, Debug)]
pub struct ModelTexture {
    pub name: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Ready-to-drop model slots. `None` means the file is not present and
/// the procedural geometry stays active for that slot.
#[derive(Default)]
pub struct ModelBundle {
    pub enemy_soldier: Option<Model>,
    pub m4a1_fp: Option<Model>,
    pub acr_fp: Option<Model>,
    pub m870_fp: Option<Model>,
    pub rpg_fp: Option<Model>,
    pub sandbag_wall: Option<Model>,
    pub ammo_crate: Option<Model>,
    pub oil_drum: Option<Model>,
    pub textures: Vec<ModelTexture>,
}

/// Read a file from `assets/` on the host or from the APK's asset manager on
/// Android (where APK assets are NOT ordinary filesystem paths).
#[cfg(target_os = "android")]
pub fn read_asset_bytes(rel_path: &str) -> Option<Vec<u8>> {
    // In NativeActivity the asset manager serves files from inside the APK.
    // Outside NativeActivity (host tests / desktop smoke runner) fall back to
    // the checked-out `assets/` directory.
    crate::platform_android::read_apk_asset(rel_path)
        .or_else(|| fs::read(Path::new("assets").join(rel_path)).ok())
}

#[cfg(not(target_os = "android"))]
pub fn read_asset_bytes(rel_path: &str) -> Option<Vec<u8>> {
    fs::read(Path::new("assets").join(rel_path)).ok()
}

/// Probe `assets/models/` (host) or APK `assets/models/` (Android) for the
/// standard model filenames and load any that are present. Missing files
/// simply leave the corresponding procedural fallback in place.
pub fn load_asset_models() -> ModelBundle {
    let mut bundle = ModelBundle::default();

    let try_load = |file: &str| -> Option<Model> {
        let rel = format!("models/{file}");
        let obj_bytes = read_asset_bytes(&rel)?;
        let mtl_name = format!("{}.mtl", Path::new(file).file_stem()?.to_string_lossy());
        let mtl_bytes = read_asset_bytes(&format!("models/{mtl_name}"))
            .map(|data| vec![(mtl_name, data)]);
        match load_obj_from_bytes(file, &obj_bytes, mtl_bytes.as_deref()) {
            Ok(m) => {
                log_model_msg(false, &format!("models: loaded {} ({} meshes)", file, m.meshes.len()));
                Some(m)
            }
            Err(e) => {
                log_model_msg(true, &format!("models: failed to load {}: {:?}", file, e));
                None
            }
        }
    };

    bundle.enemy_soldier = try_load("enemy_soldier.obj");
    bundle.m4a1_fp = try_load("m4a1_fp.obj");
    bundle.acr_fp = try_load("acr_fp.obj");
    bundle.m870_fp = try_load("m870_fp.obj");
    bundle.rpg_fp = try_load("rpg_fp.obj");
    bundle.sandbag_wall = try_load("sandbag_wall.obj");
    bundle.ammo_crate = try_load("ammo_crate.obj");
    bundle.oil_drum = try_load("oil_drum.obj");

    // Decode bundled albedo + normal PNG textures into RGBA8 for GL upload.
    for tex_file in [
        "soldier_albedo.png",
        "soldier_normal.png",
        "weapon_albedo.png",
        "weapon_normal.png",
        "prop_albedo.png",
        "prop_normal.png",
    ] {
        if let Some(bytes) = read_asset_bytes(&format!("models/{tex_file}")) {
            match decode_rgba_png(&bytes) {
                Some(mut tex) => {
                    tex.name = tex_file.to_string();
                    log_model_msg(false, &format!("models: loaded texture {} ({}x{})", tex_file, tex.width, tex.height));
                    bundle.textures.push(tex);
                }
                None => log_model_msg(true, &format!("models: failed to decode {tex_file}")),
            }
        }
    }
    bundle
}

/// Decode an 8-bit RGB/RGBA PNG into an RGBA8 buffer compatible with
/// `glTexImage2D(GL_RGBA, GL_UNSIGNED_BYTE, ...)`.
pub fn decode_rgba_png(bytes: &[u8]) -> Option<ModelTexture> {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let width = info.width;
    let height = info.height;
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for px in raw.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for px in raw.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        _ => return None,
    };
    Some(ModelTexture { name: String::new(), rgba, width, height })
}

/// Grey fallback material used when a model has no `.mtl` at all.
fn default_material() -> ModelMaterial {
    ModelMaterial {
        name: "default".into(),
        diffuse: [0.7, 0.7, 0.7],
        specular: [0.05, 0.05, 0.05],
        roughness: 0.6,
        metallic: 0.0,
        diffuse_tex: None,
        normal_tex: None,
    }
}

#[cfg(target_os = "android")]
fn log_model_msg(is_err: bool, msg: &str) {
    let prio = if is_err {
        crate::platform_android::ANDROID_LOG_ERROR
    } else {
        crate::platform_android::ANDROID_LOG_INFO
    };
    crate::platform_android::log_msg(prio, msg);
}

#[cfg(not(target_os = "android"))]
fn log_model_msg(is_err: bool, msg: &str) {
    if is_err {
        eprintln!("{msg}");
    }
}

/// Transform object-space model vertices into world space using a model matrix,
/// appending them to `out`. Normals are transformed by the rotation part only.
pub fn transform_model_vertices(model: &Model, transform: &Mat4, out: &mut Vec<Vert3D>) {
    for mesh in &model.meshes {
        for v in &mesh.verts {
            let p = transform.transform_point(Vec3::new(v.pos[0], v.pos[1], v.pos[2]));
            let n = transform.transform_dir(Vec3::new(v.norm[0], v.norm[1], v.norm[2]));
            let n_len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt().max(1e-6);
            out.push(Vert3D {
                pos: [p.x, p.y, p.z],
                norm: [n.x / n_len, n.y / n_len, n.z / n_len],
                uv: v.uv,
                col: v.col,
            });
        }
    }
}
