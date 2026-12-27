//! High-detail procedural 3D mesh builders (rounded helmets, beveled armor,
//! cylindrical weapon barrels, gloved hands, armored vehicles, props).
//!
//! Zero external assets — builds authentic MW2019-inspired silhouettes using
//! smooth-normal cylinders, domes/spheres, tapered tubes, and beveled boxes.

use crate::ai::Bot;
use crate::ballistics::WeaponKind;
use crate::map::{Prop, PropKind};
use crate::math::{lerp, Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vert3D {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    pub uv: [f32; 2],
    pub col: [f32; 4],
}

/// Push a transformed axis-aligned box with optional edge chamfer feel via slightly inset bevel tint.
pub fn push_box_xform(
    out: &mut Vec<Vert3D>,
    mat: Mat4,
    local_center: Vec3,
    size: Vec3,
    col: [f32; 4],
) {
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
    let wp: [[f32; 3]; 8] = std::array::from_fn(|i| {
        let t = mat.transform_point(corners[i]);
        [t.x, t.y, t.z]
    });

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
        let a = Vert3D {
            pos: wp[idx[0]],
            norm: n,
            uv: [0.0, 0.0],
            col,
        };
        let b = Vert3D {
            pos: wp[idx[1]],
            norm: n,
            uv: [1.0, 0.0],
            col,
        };
        let cc = Vert3D {
            pos: wp[idx[2]],
            norm: n,
            uv: [1.0, 1.0],
            col,
        };
        let d = Vert3D {
            pos: wp[idx[3]],
            norm: n,
            uv: [0.0, 1.0],
            col,
        };
        out.extend_from_slice(&[a, b, cc, a, cc, d]);
    }
}

/// Push a smooth-shaded cylinder oriented along local +Y (or rotated via `mat`).
pub fn push_cylinder_y(
    out: &mut Vec<Vert3D>,
    mat: Mat4,
    center: Vec3,
    r_bot: f32,
    r_top: f32,
    height: f32,
    segs: usize,
    col: [f32; 4],
) {
    let hh = height * 0.5;
    let step = std::f32::consts::TAU / segs as f32;
    let c_top = mat.transform_point(center + Vec3::new(0.0, hh, 0.0));
    let c_bot = mat.transform_point(center + Vec3::new(0.0, -hh, 0.0));
    let n_up = mat.transform_dir(Vec3::UP).normalize_or_zero();
    let n_dn = mat.transform_dir(Vec3::new(0.0, -1.0, 0.0)).normalize_or_zero();

    for i in 0..segs {
        let a0 = i as f32 * step;
        let a1 = (i + 1) as f32 * step;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();

        let p0b = mat.transform_point(center + Vec3::new(c0 * r_bot, -hh, s0 * r_bot));
        let p1b = mat.transform_point(center + Vec3::new(c1 * r_bot, -hh, s1 * r_bot));
        let p0t = mat.transform_point(center + Vec3::new(c0 * r_top, hh, s0 * r_top));
        let p1t = mat.transform_point(center + Vec3::new(c1 * r_top, hh, s1 * r_top));

        let n0 = mat.transform_dir(Vec3::new(c0, 0.0, s0)).normalize_or_zero();
        let n1 = mat.transform_dir(Vec3::new(c1, 0.0, s1)).normalize_or_zero();
        let u0 = i as f32 / segs as f32;
        let u1 = (i + 1) as f32 / segs as f32;

        let vb0 = Vert3D {
            pos: [p0b.x, p0b.y, p0b.z],
            norm: [n0.x, n0.y, n0.z],
            uv: [u0, 0.0],
            col,
        };
        let vb1 = Vert3D {
            pos: [p1b.x, p1b.y, p1b.z],
            norm: [n1.x, n1.y, n1.z],
            uv: [u1, 0.0],
            col,
        };
        let vt1 = Vert3D {
            pos: [p1t.x, p1t.y, p1t.z],
            norm: [n1.x, n1.y, n1.z],
            uv: [u1, 1.0],
            col,
        };
        let vt0 = Vert3D {
            pos: [p0t.x, p0t.y, p0t.z],
            norm: [n0.x, n0.y, n0.z],
            uv: [u0, 1.0],
            col,
        };
        out.extend_from_slice(&[vb0, vb1, vt1, vb0, vt1, vt0]);

        // Top cap
        out.push(Vert3D {
            pos: [c_top.x, c_top.y, c_top.z],
            norm: [n_up.x, n_up.y, n_up.z],
            uv: [0.5, 0.5],
            col,
        });
        out.push(Vert3D {
            pos: [p1t.x, p1t.y, p1t.z],
            norm: [n_up.x, n_up.y, n_up.z],
            uv: [0.5 + c1 * 0.5, 0.5 + s1 * 0.5],
            col,
        });
        out.push(Vert3D {
            pos: [p0t.x, p0t.y, p0t.z],
            norm: [n_up.x, n_up.y, n_up.z],
            uv: [0.5 + c0 * 0.5, 0.5 + s0 * 0.5],
            col,
        });

        // Bottom cap
        out.push(Vert3D {
            pos: [c_bot.x, c_bot.y, c_bot.z],
            norm: [n_dn.x, n_dn.y, n_dn.z],
            uv: [0.5, 0.5],
            col,
        });
        out.push(Vert3D {
            pos: [p0b.x, p0b.y, p0b.z],
            norm: [n_dn.x, n_dn.y, n_dn.z],
            uv: [0.5 + c0 * 0.5, 0.5 + s0 * 0.5],
            col,
        });
        out.push(Vert3D {
            pos: [p1b.x, p1b.y, p1b.z],
            norm: [n_dn.x, n_dn.y, n_dn.z],
            uv: [0.5 + c1 * 0.5, 0.5 + s1 * 0.5],
            col,
        });
    }
}

/// Push a smooth-shaded cylinder oriented along local -Z (ideal for weapon barrels!).
pub fn push_cylinder_z(
    out: &mut Vec<Vert3D>,
    mat: Mat4,
    center: Vec3,
    r_back: f32,
    r_front: f32,
    length: f32,
    segs: usize,
    col: [f32; 4],
) {
    let local = mat
        .mul(Mat4::translation(center))
        .mul(Mat4::rotate_x(std::f32::consts::FRAC_PI_2));
    push_cylinder_y(out, local, Vec3::ZERO, r_back, r_front, length, segs, col);
}

/// Push a smooth UV ellipsoid/dome (ideal for human head, helmet, shoulders, kneepads).
pub fn push_ellipsoid(
    out: &mut Vec<Vert3D>,
    mat: Mat4,
    center: Vec3,
    radii: Vec3,
    rings: usize,
    segs: usize,
    half_top_only: bool,
    col: [f32; 4],
) {
    let phi_max = if half_top_only {
        std::f32::consts::FRAC_PI_2 + 0.22
    } else {
        std::f32::consts::PI
    };
    for r in 0..rings {
        let p0 = (r as f32 / rings as f32) * phi_max;
        let p1 = ((r + 1) as f32 / rings as f32) * phi_max;
        let (sp0, cp0) = p0.sin_cos();
        let (sp1, cp1) = p1.sin_cos();
        for s in 0..segs {
            let t0 = (s as f32 / segs as f32) * std::f32::consts::TAU;
            let t1 = ((s + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            let (st0, ct0) = t0.sin_cos();
            let (st1, ct1) = t1.sin_cos();

            let pt = |sp: f32, cp: f32, st: f32, ct: f32| -> ([f32; 3], [f32; 3]) {
                let d = Vec3::new(sp * ct, cp, sp * st);
                let p = mat.transform_point(center + Vec3::new(d.x * radii.x, d.y * radii.y, d.z * radii.z));
                let n = mat.transform_dir(d).normalize_or_zero();
                ([p.x, p.y, p.z], [n.x, n.y, n.z])
            };

            let (p00, n00) = pt(sp0, cp0, st0, ct0);
            let (p10, n10) = pt(sp0, cp0, st1, ct1);
            let (p11, n11) = pt(sp1, cp1, st1, ct1);
            let (p01, n01) = pt(sp1, cp1, st0, ct0);

            out.extend_from_slice(&[
                Vert3D { pos: p00, norm: n00, uv: [0.0, 0.0], col },
                Vert3D { pos: p01, norm: n01, uv: [0.0, 1.0], col },
                Vert3D { pos: p11, norm: n11, uv: [1.0, 1.0], col },
                Vert3D { pos: p00, norm: n00, uv: [0.0, 0.0], col },
                Vert3D { pos: p11, norm: n11, uv: [1.0, 1.0], col },
                Vert3D { pos: p10, norm: n10, uv: [1.0, 0.0], col },
            ]);
        }
    }
}

/// Human-proportioned tactical soldier with rounded helmet, goggles, plate carrier,
/// shoulder pads, cylindrical limbs, gloves, kneepads, boots, rifle & skeletal animation.
pub fn push_soldier(out: &mut Vec<Vert3D>, bot: &Bot, high_detail: bool) {
    let segs = if high_detail { 8 } else { 6 };
    let death = bot.death_anim.clamp(0.0, 1.0);
    let death_tilt = death * std::f32::consts::FRAC_PI_2;
    let crouch_drop = bot.crouch_blend * 0.42;
    let flinch_back = (bot.flinch_timer * 5.0).clamp(0.0, 1.0) * 0.16 * (1.0 - death);
    let tilt = death_tilt + flinch_back;
    // Lift as the body tips backward so heels/stock never sink through the road.
    let tilt_lift = tilt.sin().abs() * 0.22;

    let base = Mat4::translation(bot.pos + Vec3::new(0.0, tilt_lift, 0.0))
        .mul(Mat4::rotate_y(bot.yaw))
        .mul(Mat4::rotate_x(tilt));

    let hit = bot.hit_flash > 0.0;
    // Realistic military palette: olive drab fatigues, slate/charcoal plate
    // carrier, muted coyote tan pouches, ranger green helmet, natural skin.
    let uniform = if hit { [0.95, 0.78, 0.70, 1.0] } else { [0.24, 0.27, 0.22, 1.0] };
    let uniform_dk = if hit { [0.85, 0.65, 0.58, 1.0] } else { [0.17, 0.19, 0.16, 1.0] };
    let vest = if hit { [0.92, 0.50, 0.42, 1.0] } else { [0.24, 0.26, 0.28, 1.0] };
    let coyote = if hit { [0.94, 0.62, 0.45, 1.0] } else { [0.42, 0.36, 0.27, 1.0] };
    let helmet = if hit { [0.95, 0.72, 0.62, 1.0] } else { [0.25, 0.29, 0.22, 1.0] };
    let goggle = [0.12, 0.14, 0.16, 1.0];
    let visor_trim = [0.84, 0.28, 0.20, 1.0];
    let skin = [0.64, 0.48, 0.36, 1.0];
    let boot = [0.11, 0.10, 0.09, 1.0];
    let glove = [0.14, 0.13, 0.12, 1.0];

    let leg_amp = (0.36 * bot.move_blend) * (1.0 - bot.death_anim);
    let leg_swing = bot.walk_phase.sin() * leg_amp;
    let knee_bend = bot.crouch_blend * 0.55;
    let bob = (bot.walk_phase * 2.0).sin().abs() * 0.03 * bot.move_blend;

    // Legs (thigh + knee pad + shin + combat boot)
    for (side, swing) in [(-0.125f32, leg_swing), (0.125f32, -leg_swing)] {
        let hip = base
            .mul(Mat4::translation(Vec3::new(side, 0.84 - crouch_drop * 0.75, 0.0)))
            .mul(Mat4::rotate_x(swing + knee_bend));
        // Thigh
        push_cylinder_y(out, hip, Vec3::new(0.0, -0.20, 0.0), 0.095, 0.080, 0.40, segs, uniform);
        // Knee + shin
        let knee = hip
            .mul(Mat4::translation(Vec3::new(0.0, -0.40, 0.0)))
            .mul(Mat4::rotate_x(-knee_bend * 1.45 - (swing.max(0.0) * 0.55)));
        push_ellipsoid(out, knee, Vec3::new(0.0, 0.0, -0.068), Vec3::new(0.068, 0.072, 0.045), 3, 6, false, vest);
        push_cylinder_y(out, knee, Vec3::new(0.0, -0.21, 0.0), 0.076, 0.064, 0.40, segs, uniform_dk);
        // Combat boot
        push_box_xform(out, knee, Vec3::new(0.0, -0.385, -0.055), Vec3::new(0.115, 0.11, 0.23), boot);
    }

    // Pelvis + belt pouches
    let torso = base
        .mul(Mat4::translation(Vec3::new(0.0, 0.90 - crouch_drop + bob, 0.0)))
        .mul(Mat4::rotate_x(bot.crouch_blend * 0.22 + bot.aim_blend * 0.06));
    push_cylinder_y(out, torso, Vec3::new(0.0, 0.0, 0.0), 0.165, 0.175, 0.18, segs, uniform_dk);
    // Chest torso (natural tapered silhouette)
    push_cylinder_y(out, torso, Vec3::new(0.0, 0.26, 0.0), 0.165, 0.205, 0.42, segs, uniform);
    // Tactical plate carrier vest + mag pouches + back pack
    push_box_xform(out, torso, Vec3::new(0.0, 0.26, 0.0), Vec3::new(0.36, 0.36, 0.25), vest);
    push_box_xform(out, torso, Vec3::new(-0.08, 0.17, -0.14), Vec3::new(0.07, 0.11, 0.04), coyote);
    push_box_xform(out, torso, Vec3::new(0.0, 0.17, -0.14), Vec3::new(0.07, 0.11, 0.04), coyote);
    push_box_xform(out, torso, Vec3::new(0.08, 0.17, -0.14), Vec3::new(0.07, 0.11, 0.04), coyote);
    push_box_xform(out, torso, Vec3::new(0.0, 0.27, 0.16), Vec3::new(0.24, 0.28, 0.10), uniform_dk);

    // Shoulder pads (smooth rounded armor)
    push_ellipsoid(out, torso, Vec3::new(-0.23, 0.43, 0.0), Vec3::new(0.088, 0.088, 0.095), 3, 6, false, vest);
    push_ellipsoid(out, torso, Vec3::new(0.23, 0.43, 0.0), Vec3::new(0.088, 0.088, 0.095), 3, 6, false, vest);
    // Subtle hostile shoulder ID strip
    push_box_xform(out, torso, Vec3::new(-0.29, 0.43, 0.0), Vec3::new(0.02, 0.055, 0.08), visor_trim);
    push_box_xform(out, torso, Vec3::new(0.29, 0.43, 0.0), Vec3::new(0.02, 0.055, 0.08), visor_trim);

    // Neck + rounded head + tactical helmet dome + goggles
    push_cylinder_y(out, torso, Vec3::new(0.0, 0.52, 0.0), 0.062, 0.058, 0.10, 6, skin);
    push_ellipsoid(out, torso, Vec3::new(0.0, 0.64, 0.0), Vec3::new(0.112, 0.132, 0.122), 5, segs, false, skin);
    // Rounded ballistic helmet dome
    push_ellipsoid(out, torso, Vec3::new(0.0, 0.675, 0.01), Vec3::new(0.132, 0.138, 0.146), 5, segs, true, helmet);
    // Helmet NVG mount & tactical goggles
    push_box_xform(out, torso, Vec3::new(0.0, 0.72, -0.13), Vec3::new(0.05, 0.045, 0.04), vest);
    push_box_xform(out, torso, Vec3::new(0.0, 0.655, -0.118), Vec3::new(0.19, 0.058, 0.042), goggle);
    push_box_xform(out, torso, Vec3::new(0.0, 0.655, -0.140), Vec3::new(0.14, 0.022, 0.012), visor_trim);

    // Arms & detailed rifle aimed along pitch
    let gun_pitch = lerp(0.18, bot.pitch * 0.75, bot.aim_blend);
    let gun = torso
        .mul(Mat4::translation(Vec3::new(0.17, 0.36, -0.18)))
        .mul(Mat4::rotate_x(gun_pitch));
    // Right upper arm + forearm + gloved trigger hand
    push_cylinder_z(out, gun, Vec3::new(0.05, 0.0, 0.14), 0.052, 0.046, 0.28, 6, uniform);
    push_ellipsoid(out, gun, Vec3::new(0.01, -0.02, -0.01), Vec3::new(0.044, 0.044, 0.048), 3, 6, false, glove);
    // Left support arm reaching forward under handguard
    let l_arm = torso
        .mul(Mat4::translation(Vec3::new(-0.04, 0.32, -0.34)))
        .mul(Mat4::rotate_y(-0.55))
        .mul(Mat4::rotate_x(gun_pitch * 0.7));
    push_cylinder_z(out, l_arm, Vec3::new(-0.08, 0.0, 0.18), 0.050, 0.044, 0.36, 6, uniform);
    push_ellipsoid(out, gun, Vec3::new(0.0, -0.02, -0.26), Vec3::new(0.044, 0.044, 0.048), 3, 6, false, glove);

    // Enemy tactical rifle
    let steel = [0.13, 0.14, 0.15, 1.0];
    let polymer = [0.19, 0.18, 0.16, 1.0];
    push_box_xform(out, gun, Vec3::new(0.0, 0.02, -0.14), Vec3::new(0.055, 0.082, 0.34), steel);
    push_box_xform(out, gun, Vec3::new(0.0, 0.01, 0.10), Vec3::new(0.046, 0.072, 0.18), polymer); // stock
    push_cylinder_z(out, gun, Vec3::new(0.0, 0.028, -0.44), 0.016, 0.016, 0.30, 6, steel); // barrel
    push_box_xform(out, gun, Vec3::new(0.0, -0.075, -0.18), Vec3::new(0.038, 0.14, 0.068), polymer); // mag
}

/// First-person high-detail weapon viewmodels with gloved hands, cylindrical barrels,
/// rails, holographic optic, magazine reload animation, sprint tilt, and lean roll.
pub fn push_viewmodel(
    out: &mut Vec<Vert3D>,
    weapon: WeaponKind,
    ads: f32,
    bob: f32,
    recoil_kick: f32,
    reload_progress: f32,
    is_reloading: bool,
    pump_anim: f32,
    switch_timer: f32,
    sprint_blend: f32,
    lean_dir: f32,
    mag_count: i32,
) {
    let bob_x = bob.cos() * 0.011 * (1.0 - ads * 0.86);
    let bob_y = (bob * 2.0).sin().abs() * 0.013 * (1.0 - ads * 0.86);
    let rel_sin = if is_reloading {
        (reload_progress * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    let mag_drop = if is_reloading {
        if reload_progress < 0.45 {
            (reload_progress / 0.45) * 0.24
        } else {
            ((1.0 - reload_progress) / 0.55) * 0.24
        }
    } else {
        0.0
    };
    let sw_drop = (switch_timer / 0.24).clamp(0.0, 1.0) * 0.26;
    let kick_z = recoil_kick * 0.13;
    let kick_p = recoil_kick * 0.28;

    let (base_x, base_y, base_z) = match weapon {
        WeaponKind::M4a1 => (lerp(0.22, 0.0, ads), lerp(-0.22, -0.142, ads), lerp(-0.44, -0.32, ads)),
        WeaponKind::Acr => (lerp(0.23, 0.0, ads), lerp(-0.22, -0.146, ads), lerp(-0.45, -0.33, ads)),
        WeaponKind::Shotgun => (lerp(0.24, 0.0, ads), lerp(-0.24, -0.15, ads), lerp(-0.46, -0.34, ads)),
        WeaponKind::Rpg => (lerp(0.26, 0.04, ads), lerp(-0.20, -0.12, ads), lerp(-0.40, -0.32, ads)),
    };
    let pos = Vec3::new(
        base_x + bob_x - sprint_blend * 0.08 + lean_dir * 0.03,
        base_y - bob_y - rel_sin * 0.12 - sw_drop - sprint_blend * 0.04,
        base_z + kick_z,
    );
    let m = Mat4::translation(pos)
        .mul(Mat4::rotate_y(sprint_blend * 0.42))
        .mul(Mat4::rotate_x(kick_p - rel_sin * 0.38 - sprint_blend * 0.18))
        .mul(Mat4::rotate_z(rel_sin * 0.28 - lean_dir * 0.14 + sprint_blend * 0.22));

    let gunmetal = [0.20, 0.21, 0.22, 1.0];
    let dark = [0.10, 0.11, 0.12, 1.0];
    let tan = [0.54, 0.47, 0.35, 1.0];
    let fde = [0.46, 0.41, 0.32, 1.0];
    let wood = [0.44, 0.26, 0.14, 1.0];
    let olive = [0.26, 0.32, 0.22, 1.0];
    let glove = [0.18, 0.17, 0.15, 1.0];
    let sleeve = [0.24, 0.27, 0.22, 1.0];

    // Gloved tactical hands holding weapon
    push_ellipsoid(out, m, Vec3::new(0.0, -0.09, 0.08), Vec3::new(0.042, 0.042, 0.055), 3, 6, false, glove);
    push_cylinder_z(out, m, Vec3::new(0.06, -0.14, 0.28), 0.050, 0.042, 0.32, 6, sleeve);
    push_ellipsoid(out, m, Vec3::new(-0.025, -0.055 - mag_drop * 0.5, -0.22), Vec3::new(0.042, 0.038, 0.052), 3, 6, false, glove);
    push_cylinder_z(out, m, Vec3::new(-0.11, -0.11, -0.06), 0.046, 0.038, 0.32, 6, sleeve);

    match weapon {
        WeaponKind::M4a1 => {
            // Classic black/gunmetal M4A1 receiver + cylindrical handguard & barrel + holo sight
            push_box_xform(out, m, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.068, 0.088, 0.30), gunmetal);
            push_box_xform(out, m, Vec3::new(0.0, -0.042, 0.04), Vec3::new(0.062, 0.048, 0.22), dark);
            // Round quad-rail handguard
            push_cylinder_z(out, m, Vec3::new(0.0, 0.010, -0.25), 0.034, 0.034, 0.24, 8, dark);
            // Top picatinny rail teeth
            push_box_xform(out, m, Vec3::new(0.0, 0.048, -0.10), Vec3::new(0.030, 0.014, 0.42), gunmetal);
            // Cylindrical barrel + flash hider
            push_cylinder_z(out, m, Vec3::new(0.0, 0.012, -0.45), 0.013, 0.012, 0.24, 8, dark);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.012, -0.57), 0.017, 0.015, 0.055, 8, gunmetal);
            // Front triangular sight post
            push_box_xform(out, m, Vec3::new(0.0, 0.052, -0.37), Vec3::new(0.012, 0.052, 0.018), dark);
            // Animated magazine
            push_box_xform(out, m, Vec3::new(0.0, -0.115 - mag_drop, -0.05), Vec3::new(0.038, 0.145, 0.068), dark);
            // Holographic optic + crisp glowing red dot
            push_box_xform(out, m, Vec3::new(0.0, 0.065, 0.01), Vec3::new(0.048, 0.016, 0.082), dark);
            push_box_xform(out, m, Vec3::new(-0.024, 0.092, 0.01), Vec3::new(0.008, 0.044, 0.054), dark);
            push_box_xform(out, m, Vec3::new(0.024, 0.092, 0.01), Vec3::new(0.008, 0.044, 0.054), dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.112, 0.01), Vec3::new(0.056, 0.008, 0.054), dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.092, -0.005), Vec3::new(0.007, 0.007, 0.007), [1.0, 0.20, 0.14, 1.0]);
            // Foregrip
            push_cylinder_y(out, m, Vec3::new(0.0, -0.066, -0.24), 0.016, 0.018, 0.095, 6, dark);
        }
        WeaponKind::Acr => {
            // Sleek tan/FDE ACR 6.8 modular chassis with tactical reflex sight
            push_box_xform(out, m, Vec3::new(0.0, 0.005, -0.02), Vec3::new(0.072, 0.092, 0.36), tan);
            push_box_xform(out, m, Vec3::new(0.0, -0.045, 0.04), Vec3::new(0.064, 0.048, 0.26), fde);
            push_box_xform(out, m, Vec3::new(0.0, 0.005, -0.27), Vec3::new(0.060, 0.074, 0.24), tan);
            push_box_xform(out, m, Vec3::new(0.0, 0.053, -0.10), Vec3::new(0.032, 0.014, 0.44), dark);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.012, -0.47), 0.013, 0.012, 0.22, 8, gunmetal);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.012, -0.58), 0.018, 0.016, 0.06, 8, dark);
            push_box_xform(out, m, Vec3::new(0.0, -0.12 - mag_drop, -0.06), Vec3::new(0.038, 0.145, 0.072), fde);
            // Low-profile armored red-dot optic (HUD draws the aperture ring)
            push_cylinder_z(out, m, Vec3::new(0.0, 0.092, 0.01), 0.026, 0.026, 0.095, 10, dark);
            push_box_xform(out, m, Vec3::new(0.0, 0.092, -0.035), Vec3::new(0.006, 0.006, 0.006), [0.32, 1.0, 0.44, 1.0]);
            push_box_xform(out, m, Vec3::new(0.0, -0.06, -0.28), Vec3::new(0.032, 0.088, 0.044), dark);
        }
        WeaponKind::Shotgun => {
            // Chunky M870 tactical receiver + smooth cylindrical barrel + tube mag + wood pump
            push_box_xform(out, m, Vec3::new(0.0, 0.0, 0.02), Vec3::new(0.080, 0.100, 0.30), gunmetal);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.032, -0.34), 0.022, 0.020, 0.50, 10, dark);
            push_cylinder_z(out, m, Vec3::new(0.0, -0.020, -0.30), 0.019, 0.019, 0.44, 8, gunmetal);
            let pump_back = (pump_anim * std::f32::consts::PI).sin() * 0.11;
            push_cylinder_z(out, m, Vec3::new(0.0, -0.024, -0.27 + pump_back), 0.035, 0.035, 0.17, 10, wood);
            push_ellipsoid(out, m, Vec3::new(0.0, 0.060, -0.56), Vec3::new(0.008, 0.008, 0.008), 3, 6, false, [0.98, 0.84, 0.30, 1.0]);
        }
        WeaponKind::Rpg => {
            // Cylindrical olive steel launch tube + wooden heat shield + flared exhaust
            push_cylinder_z(out, m, Vec3::new(0.0, 0.0, -0.10), 0.046, 0.046, 0.72, 12, olive);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.0, -0.02), 0.056, 0.056, 0.24, 12, wood);
            push_cylinder_z(out, m, Vec3::new(0.0, 0.0, 0.29), 0.062, 0.046, 0.10, 10, dark);
            push_box_xform(out, m, Vec3::new(0.0, -0.088, -0.16), Vec3::new(0.040, 0.12, 0.050), wood);
            // Front sight post (blade centred on the crosshair in ADS)
            push_box_xform(out, m, Vec3::new(-0.04, 0.115, -0.42), Vec3::new(0.010, 0.105, 0.018), dark);
            // Rear sight: open-top U-notch cutout — protective ears flank the
            // post line left/right and the bridge sits below, forming the notch.
            push_box_xform(out, m, Vec3::new(-0.057, 0.072, 0.18), Vec3::new(0.012, 0.040, 0.018), dark);
            push_box_xform(out, m, Vec3::new(-0.023, 0.072, 0.18), Vec3::new(0.012, 0.040, 0.018), dark);
            push_box_xform(out, m, Vec3::new(-0.04, 0.052, 0.18), Vec3::new(0.046, 0.013, 0.018), dark);
            if mag_count > 0 {
                push_cylinder_z(out, m, Vec3::new(0.0, 0.0, -0.52), 0.045, 0.068, 0.16, 10, olive);
                push_cylinder_z(out, m, Vec3::new(0.0, 0.0, -0.64), 0.068, 0.020, 0.12, 10, [0.88, 0.56, 0.16, 1.0]);
            }
        }
    }
}

/// Detailed 3D environment props: Armored Truck, Burnt Car, Oil Drums, Intel Terminal,
/// Extraction Flare, Tactical Lights, Tables, Sandbag walls, Rubble piles.
pub fn push_prop(out: &mut Vec<Vert3D>, prop: &Prop, time: f32) {
    let m = Mat4::translation(prop.pos)
        .mul(Mat4::rotate_y(prop.yaw))
        .mul(Mat4::scale(Vec3::new(prop.scale, prop.scale, prop.scale)));

    match prop.kind {
        PropKind::ArmoredTruck => {
            let olive = [0.27, 0.30, 0.23, 1.0];
            let olive_dk = [0.19, 0.22, 0.17, 1.0];
            let tire = [0.09, 0.09, 0.09, 1.0];
            let glass = [0.18, 0.24, 0.28, 1.0];
            // Chassis & armored cab
            push_box_xform(out, m, Vec3::new(0.0, 0.85, 0.0), Vec3::new(2.2, 0.65, 4.6), olive_dk);
            push_box_xform(out, m, Vec3::new(0.0, 1.55, 0.55), Vec3::new(2.1, 0.95, 2.2), olive);
            push_box_xform(out, m, Vec3::new(0.0, 1.48, -1.15), Vec3::new(2.15, 0.92, 1.5), olive);
            // Sloped windshield visor & armored bumper
            push_box_xform(out, m, Vec3::new(0.0, 1.66, -0.58), Vec3::new(1.75, 0.42, 0.12), glass);
            push_box_xform(out, m, Vec3::new(0.0, 0.72, -2.35), Vec3::new(2.25, 0.32, 0.24), [0.14, 0.14, 0.14, 1.0]);
            // Roof hatch & turret ring
            push_cylinder_y(out, m, Vec3::new(0.0, 2.12, 0.35), 0.48, 0.48, 0.18, 10, olive_dk);
            // 4 rugged rubber tires with rims
            for (tx, tz) in [(-1.05, -1.35), (1.05, -1.35), (-1.05, 1.35), (1.05, 1.35)] {
                let wm = m
                    .mul(Mat4::translation(Vec3::new(tx, 0.48, tz)))
                    .mul(Mat4::rotate_z(std::f32::consts::FRAC_PI_2));
                push_cylinder_y(out, wm, Vec3::ZERO, 0.48, 0.48, 0.34, 10, tire);
                push_cylinder_y(out, wm, Vec3::ZERO, 0.24, 0.24, 0.38, 8, [0.30, 0.32, 0.26, 1.0]);
            }
        }
        PropKind::BurntCar => {
            let char = [0.22, 0.19, 0.17, 1.0];
            let rust = [0.34, 0.20, 0.14, 1.0];
            let tire = [0.08, 0.08, 0.08, 1.0];
            push_box_xform(out, m, Vec3::new(0.0, 0.56, 0.0), Vec3::new(1.75, 0.58, 3.6), rust);
            push_box_xform(out, m, Vec3::new(0.0, 1.06, 0.20), Vec3::new(1.52, 0.52, 1.7), char);
            for (tx, tz) in [(-0.88, -1.1), (0.88, -1.1), (-0.88, 1.1), (0.88, 1.1)] {
                let wm = m
                    .mul(Mat4::translation(Vec3::new(tx, 0.34, tz)))
                    .mul(Mat4::rotate_z(std::f32::consts::FRAC_PI_2));
                push_cylinder_y(out, wm, Vec3::ZERO, 0.32, 0.32, 0.22, 8, tire);
            }
        }
        PropKind::OilDrumRed | PropKind::OilDrumOlive => {
            let c = if prop.kind == PropKind::OilDrumRed {
                [0.62, 0.22, 0.18, 1.0]
            } else {
                [0.32, 0.38, 0.26, 1.0]
            };
            push_cylinder_y(out, m, Vec3::new(0.0, 0.50, 0.0), 0.30, 0.30, 1.0, 12, c);
            push_cylinder_y(out, m, Vec3::new(0.0, 0.32, 0.0), 0.315, 0.315, 0.06, 12, [0.18, 0.18, 0.18, 1.0]);
            push_cylinder_y(out, m, Vec3::new(0.0, 0.68, 0.0), 0.315, 0.315, 0.06, 12, [0.18, 0.18, 0.18, 1.0]);
        }
        PropKind::IntelTerminal => {
            let pulse = 0.72 + 0.28 * (time * 3.8).sin();
            // Toughbook military laptop case & glowing cyan screen
            push_box_xform(out, m, Vec3::new(0.0, 0.04, 0.0), Vec3::new(0.58, 0.07, 0.42), [0.16, 0.18, 0.17, 1.0]);
            let lid = m
                .mul(Mat4::translation(Vec3::new(0.0, 0.08, -0.18)))
                .mul(Mat4::rotate_x(-0.26));
            push_box_xform(out, lid, Vec3::new(0.0, 0.18, 0.0), Vec3::new(0.54, 0.36, 0.03), [0.14, 0.16, 0.16, 1.0]);
            push_box_xform(
                out,
                lid,
                Vec3::new(0.0, 0.18, 0.022),
                Vec3::new(0.46, 0.28, 0.008),
                [0.18 * pulse, 0.85 * pulse, 1.0 * pulse, 1.0],
            );
        }
        PropKind::ExtractionFlare => {
            let pulse = 0.75 + 0.25 * (time * 6.5).sin();
            push_cylinder_y(out, m, Vec3::new(0.0, 0.12, 0.0), 0.08, 0.08, 0.24, 8, [0.35, 0.38, 0.36, 1.0]);
            push_ellipsoid(
                out,
                m,
                Vec3::new(0.0, 0.26, 0.0),
                Vec3::new(0.14 * pulse, 0.18 * pulse, 0.14 * pulse),
                4,
                8,
                false,
                [0.25, 1.0, 0.44, 1.0],
            );
        }
        PropKind::TacticalLight => {
            push_box_xform(out, m, Vec3::ZERO, Vec3::new(0.95, 0.08, 0.22), [0.22, 0.24, 0.24, 1.0]);
            push_box_xform(out, m, Vec3::new(0.0, -0.05, 0.0), Vec3::new(0.84, 0.03, 0.14), [0.95, 0.90, 0.76, 1.0]);
        }
        PropKind::Table => {
            let wood = [0.42, 0.30, 0.20, 1.0];
            push_box_xform(out, m, Vec3::new(0.0, 0.82, 0.0), Vec3::new(1.6, 0.06, 1.0), wood);
            for (lx, lz) in [(-0.72, -0.42), (0.72, -0.42), (-0.72, 0.42), (0.72, 0.42)] {
                push_box_xform(out, m, Vec3::new(lx, 0.41, lz), Vec3::new(0.07, 0.82, 0.07), [0.18, 0.18, 0.18, 1.0]);
            }
        }
        PropKind::SandbagWall => {
            let bag = [0.58, 0.52, 0.40, 1.0];
            for row in 0..3 {
                let y = 0.16 + row as f32 * 0.28;
                let off = if row % 2 == 0 { 0.0 } else { 0.22 };
                for i in -2..=2 {
                    push_ellipsoid(
                        out,
                        m,
                        Vec3::new(i as f32 * 0.58 + off, y, 0.0),
                        Vec3::new(0.32, 0.15, 0.22),
                        3,
                        6,
                        false,
                        bag,
                    );
                }
            }
        }
        PropKind::AmmoCrate => {
            let olive = [0.26, 0.29, 0.20, 1.0];
            let wood = [0.34, 0.22, 0.13, 1.0];
            push_box_xform(out, m, Vec3::new(0.0, 0.27, 0.0), Vec3::new(0.86, 0.52, 0.56), olive);
            push_box_xform(out, m, Vec3::new(0.0, 0.54, 0.0), Vec3::new(0.90, 0.04, 0.60), wood);
            for sx in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    push_box_xform(out, m, Vec3::new(sx * 0.41, 0.27, sz * 0.26), Vec3::new(0.06, 0.54, 0.06), wood);
                }
            }
        }
        PropKind::RubblePile => {
            let stone = [0.46, 0.44, 0.40, 1.0];
            let dark = [0.36, 0.34, 0.32, 1.0];
            push_ellipsoid(out, m, Vec3::new(0.0, 0.14, 0.0), Vec3::new(0.85, 0.28, 0.65), 3, 6, true, stone);
            push_box_xform(out, m, Vec3::new(0.35, 0.22, -0.2), Vec3::new(0.36, 0.22, 0.32), dark);
            push_box_xform(out, m, Vec3::new(-0.32, 0.18, 0.25), Vec3::new(0.42, 0.18, 0.26), stone);
        }
    }
}
