//! Procedural PBR-inspired albedo + tangent-space normal map generator (128x128 RGBA8).
//!
//! Zero external image files — generates rich weathered concrete, cracked brick,
//! damaged plaster, damp asphalt, rusted metal, wood crates, wooden doors, hazard
//! breach panels, ground rubble, sandbags, tactical fabric, and dirty glass.

use crate::math::Rng;

pub const TEX_SIZE: usize = 128;
pub const TEX_COUNT: usize = 12;

/// Texture IDs mapped from `Material::tex_id()`:
/// 0 Concrete, 1 HouseWall(Brick), 2 Wood, 3 Door, 4 BreachPanel, 5 Ground,
/// 6 Metal, 7 Asphalt, 8 Plaster, 9 Sandbag, 10 RustedMetal, 11 Fabric.
pub struct TexturePair {
    pub albedo: Vec<u8>,
    pub normal: Vec<u8>,
}

pub fn generate_all() -> Vec<TexturePair> {
    vec![
        with_normal(gen_concrete(101), 2.2),
        with_normal(gen_brick_wall(202), 3.0),
        with_normal(gen_wood_crate(303), 2.8),
        with_normal(gen_wood_door(404), 2.6),
        with_normal(gen_breach_panel(505), 3.2),
        with_normal(gen_ground(606), 2.0),
        with_normal(gen_metal(707), 1.8),
        with_normal(gen_asphalt(808), 1.6),
        with_normal(gen_plaster(909), 2.4),
        with_normal(gen_sandbag(1010), 2.8),
        with_normal(gen_rusted_metal(1111), 2.6),
        with_normal(gen_fabric(1212), 1.7),
    ]
}

/// Derive a smooth tangent-space normal map from albedo luminance using Sobel gradients.
fn with_normal(albedo: Vec<u8>, strength: f32) -> TexturePair {
    let mut normal = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    let lum = |x: i32, y: i32| -> f32 {
        let wx = ((x % TEX_SIZE as i32) + TEX_SIZE as i32) as usize % TEX_SIZE;
        let wy = ((y % TEX_SIZE as i32) + TEX_SIZE as i32) as usize % TEX_SIZE;
        let i = (wy * TEX_SIZE + wx) * 4;
        (albedo[i] as f32 * 0.299 + albedo[i + 1] as f32 * 0.587 + albedo[i + 2] as f32 * 0.114)
            / 255.0
    };
    for y in 0..TEX_SIZE as i32 {
        for x in 0..TEX_SIZE as i32 {
            let tl = lum(x - 1, y - 1);
            let t = lum(x, y - 1);
            let tr = lum(x + 1, y - 1);
            let l = lum(x - 1, y);
            let r = lum(x + 1, y);
            let bl = lum(x - 1, y + 1);
            let b = lum(x, y + 1);
            let br = lum(x + 1, y + 1);
            let dx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
            let dy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
            let mut nx = -dx * strength;
            let mut ny = -dy * strength;
            let mut nz = 1.0f32;
            let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
            nx /= len;
            ny /= len;
            nz /= len;
            let i = ((y as usize) * TEX_SIZE + (x as usize)) * 4;
            normal[i] = ((nx * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            normal[i + 1] = ((ny * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            normal[i + 2] = ((nz * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            normal[i + 3] = 255;
        }
    }
    TexturePair { albedo, normal }
}

#[inline]
fn px(buf: &mut [u8], x: usize, y: usize, r: f32, g: f32, b: f32) {
    let i = (y * TEX_SIZE + x) * 4;
    buf[i] = r.clamp(0.0, 255.0) as u8;
    buf[i + 1] = g.clamp(0.0, 255.0) as u8;
    buf[i + 2] = b.clamp(0.0, 255.0) as u8;
    buf[i + 3] = 255;
}

fn hash2(x: usize, y: usize, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(1_442_695_041);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn value_noise(x: f32, y: f32, period: usize, seed: u32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p = period as i32;
    let wrap = |v: i32| ((v % p) + p) % p;
    let n00 = hash2(wrap(x0) as usize, wrap(y0) as usize, seed);
    let n10 = hash2(wrap(x0 + 1) as usize, wrap(y0) as usize, seed);
    let n01 = hash2(wrap(x0) as usize, wrap(y0 + 1) as usize, seed);
    let n11 = hash2(wrap(x0 + 1) as usize, wrap(y0 + 1) as usize, seed);
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    a + (b - a) * v
}

fn fbm(x: f32, y: f32, base_p: usize, seed: u32) -> f32 {
    let n1 = value_noise(x, y, base_p, seed);
    let n2 = value_noise(x * 2.0, y * 2.0, base_p * 2, seed + 17);
    let n3 = value_noise(x * 4.0, y * 4.0, base_p * 4, seed + 41);
    n1 * 0.55 + n2 * 0.30 + n3 * 0.15
}

fn gen_concrete(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        let stain = (y as f32 / TEX_SIZE as f32).powf(2.6) * 24.0;
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 8, seed);
            let speck = hash2(x, y, seed + 91) * 14.0 - 7.0;
            let mut v = 132.0 + (n - 0.5) * 48.0 + speck - stain;
            if y % 64 == 0 || x % 128 == 0 {
                v -= 30.0;
            }
            if (y % 64 == 10 || y % 64 == 54) && (x % 64 == 12 || x % 64 == 52) {
                v -= 34.0;
            }
            // Subtle hairline crack
            let crack = ((x as f32 * 0.45 + value_noise(x as f32 / 8.0, y as f32 / 8.0, 16, seed + 5) * 6.0)
                - (y as f32 * 0.8 + 12.0))
                .abs();
            if crack < 1.1 && x > 18 && x < 98 {
                v -= 28.0;
            }
            px(&mut buf, x, y, v * 0.98, v * 0.99, v * 0.96);
        }
    }
    buf
}

fn gen_brick_wall(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        let grime = (y as f32 / TEX_SIZE as f32).powf(2.1) * 32.0;
        let row = y / 16;
        let shift = if row % 2 == 0 { 0 } else { 16 };
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 8, seed);
            let grit = hash2(x, y, seed + 33) * 12.0 - 6.0;
            let bx = (x + shift) % 32;
            let by = y % 16;
            let mortar = by <= 1 || bx <= 1;
            let brick_id = (x + shift) / 32;
            let vary = (hash2(brick_id, row, seed + 77) - 0.5) * 26.0;
            if mortar {
                let m = 112.0 + (n - 0.5) * 22.0 + grit - grime * 0.6;
                px(&mut buf, x, y, m, m * 0.98, m * 0.92);
            } else {
                let edge_bevel = if by == 2 || bx == 2 {
                    10.0
                } else if by == 15 || bx == 31 {
                    -12.0
                } else {
                    0.0
                };
                let r = 138.0 + vary + (n - 0.5) * 28.0 + grit - grime + edge_bevel;
                let g = 104.0 + vary * 0.65 + (n - 0.5) * 24.0 + grit - grime + edge_bevel * 0.8;
                let b = 82.0 + vary * 0.45 + (n - 0.5) * 20.0 + grit - grime + edge_bevel * 0.7;
                px(&mut buf, x, y, r, g, b);
            }
        }
    }
    buf
}

fn gen_wood_crate(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    let mut rng = Rng::new(seed as u64);
    for y in 0..TEX_SIZE {
        let plank = y / 32;
        let plank_tint = (hash2(plank, 1, seed) - 0.5) * 18.0;
        for x in 0..TEX_SIZE {
            let grain = value_noise(x as f32 / 32.0, y as f32 / 4.0, 4, seed + 7);
            let fine = rng.range(-4.0, 4.0);
            let mut r = 148.0 + (grain - 0.5) * 42.0 + plank_tint + fine;
            let mut g = 108.0 + (grain - 0.5) * 32.0 + plank_tint * 0.8 + fine;
            let mut b = 68.0 + (grain - 0.5) * 22.0 + plank_tint * 0.5 + fine;
            if y % 32 == 0 || y % 32 == 1 {
                r -= 46.0;
                g -= 38.0;
                b -= 26.0;
            }
            let border = x < 12 || x >= TEX_SIZE - 12 || y < 12 || y >= TEX_SIZE - 12;
            let d1 = ((x as i32) - (y as i32)).abs() <= 7;
            let d2 = ((x as i32) + (y as i32) - (TEX_SIZE as i32 - 1)).abs() <= 7;
            if border || d1 || d2 {
                r = r * 0.80 + 14.0;
                g = g * 0.76 + 10.0;
                b = b * 0.70 + 6.0;
            }
            if (x == 6 || x == TEX_SIZE - 7) && (y == 6 || y == TEX_SIZE - 7 || y == 42 || y == 86) {
                r = 40.0;
                g = 38.0;
                b = 36.0;
            }
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_wood_door(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let grain = value_noise(x as f32 / 5.0, y as f32 / 24.0, 20, seed);
            let mut r = 114.0 + (grain - 0.5) * 32.0;
            let mut g = 74.0 + (grain - 0.5) * 22.0;
            let mut b = 46.0 + (grain - 0.5) * 14.0;
            let outer = x < 10 || x >= TEX_SIZE - 10 || y < 8 || y >= TEX_SIZE - 8;
            let mid = (56..70).contains(&y);
            let upper = (18..48).contains(&y) && (22..TEX_SIZE - 22).contains(&x);
            let lower = (78..112).contains(&y) && (22..TEX_SIZE - 22).contains(&x);
            if outer || mid {
                r -= 14.0;
                g -= 10.0;
                b -= 8.0;
            } else if upper || lower {
                if y == 18 || y == 78 || x == 22 {
                    r -= 28.0;
                    g -= 22.0;
                    b -= 16.0;
                } else if y == 47 || y == 111 || x == TEX_SIZE - 23 {
                    r += 16.0;
                    g += 12.0;
                    b += 8.0;
                } else {
                    r -= 8.0;
                    g -= 6.0;
                    b -= 4.0;
                }
            }
            // Tactical iron latch/handle
            if (96..112).contains(&x) && (60..68).contains(&y) {
                r = 168.0;
                g = 148.0;
                b = 88.0;
            }
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_breach_panel(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 14.0, y as f32 / 14.0, 9, seed);
            let mut r = 134.0 + (n - 0.5) * 34.0;
            let mut g = 98.0 + (n - 0.5) * 26.0;
            let mut b = 64.0 + (n - 0.5) * 20.0;
            if x % 24 == 0 {
                r -= 28.0;
                g -= 22.0;
                b -= 16.0;
            }
            let border = x < 10 || x >= TEX_SIZE - 10 || y < 10 || y >= TEX_SIZE - 10;
            if border {
                if ((x + y) / 10) % 2 == 0 {
                    r = 220.0;
                    g = 152.0;
                    b = 30.0;
                } else {
                    r = 38.0;
                    g = 36.0;
                    b = 34.0;
                }
            } else {
                let d1 = ((x as i32) - (y as i32)).abs();
                let d2 = ((x as i32) + (y as i32) - (TEX_SIZE as i32 - 1)).abs();
                let in_x = (24..TEX_SIZE - 24).contains(&x) && (24..TEX_SIZE - 24).contains(&y);
                if in_x && (d1 <= 5 || d2 <= 5) {
                    r = 216.0;
                    g = 76.0;
                    b = 30.0;
                }
            }
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_ground(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 8, seed);
            let grit = hash2(x, y, seed + 123) * 18.0 - 9.0;
            let r = 92.0 + (n - 0.5) * 34.0 + grit;
            let g = 89.0 + (n - 0.5) * 30.0 + grit;
            let b = 82.0 + (n - 0.5) * 26.0 + grit;
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_metal(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let streak = value_noise(x as f32 / 4.0, y as f32 / 18.0, 16, seed);
            let mut v = 112.0 + (streak - 0.5) * 32.0;
            if y % 16 < 2 {
                v -= 16.0;
            }
            if y % 64 == 8 && x % 32 == 8 {
                v += 30.0;
            }
            px(&mut buf, x, y, v * 0.96, v * 0.99, v * 1.02);
        }
    }
    buf
}

fn gen_asphalt(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 8, seed);
            let grit = hash2(x, y, seed + 44) * 20.0 - 10.0;
            // Damp patches darken asphalt slightly
            let damp = value_noise(x as f32 / 24.0, y as f32 / 24.0, 5, seed + 99);
            let darken = if damp > 0.62 { 16.0 } else { 0.0 };
            let mut v = 64.0 + (n - 0.5) * 26.0 + grit - darken;
            // Subtle worn dashed road stripe near center
            if (60..68).contains(&x) && (y % 64) < 34 {
                px(&mut buf, x, y, v + 88.0, v + 78.0, v + 32.0);
            } else {
                v = v.max(26.0);
                px(&mut buf, x, y, v * 0.96, v * 0.98, v * 1.02);
            }
        }
    }
    buf
}

/// Weathered grey/beige concrete slabs with subtle vertical grime streaks and
/// fine hairline cracks. Replaced the old squiggly brown-dot plaster used on
/// Zone 3 safehouse walls (v2.0.4) with a clean, realistic urban military wall.
fn gen_plaster(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    // Base concrete: light grey/beige.
    let base_r = 178.0;
    let base_g = 174.0;
    let base_b = 168.0;
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 14.0, y as f32 / 14.0, 6, seed);
            let crack = value_noise(x as f32 / 6.0, y as f32 / 6.0, 9, seed + 7);
            // Vertical grime streaks running down the wall.
            let streak = ((x as f32 / 52.0).sin() * 0.5 + 0.5)
                * ((y as f32 / TEX_SIZE as f32) * 0.45)
                * (if value_noise(x as f32 / 3.0, y as f32 / 3.0, 5, seed + 13) > 0.6 { 1.0 } else { 0.0 });
            // Fine hairline cracks (subtle darker lines).
            let hairline = if crack > 0.88 || crack < 0.04 { 0.45 } else { 0.0 };
            let dark = streak * 22.0 + hairline * 30.0;
            let r = (base_r + (n - 0.5) * 14.0 - dark).clamp(0.0, 255.0);
            let g = (base_g + (n - 0.5) * 12.0 - dark).clamp(0.0, 255.0);
            let b = (base_b + (n - 0.5) * 10.0 - dark).clamp(0.0, 255.0);
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_sandbag(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        let row = y / 22;
        let shift = if row % 2 == 0 { 0 } else { 32 };
        for x in 0..TEX_SIZE {
            let bx = (x + shift) % 64;
            let by = y % 22;
            let weave = ((x % 4) == 0 || (y % 4) == 0) as i32 as f32 * 8.0;
            let pillow = ((bx as f32 / 64.0 * std::f32::consts::PI).sin()
                * (by as f32 / 22.0 * std::f32::consts::PI).sin())
                .clamp(0.0, 1.0);
            let n = value_noise(x as f32 / 8.0, y as f32 / 8.0, 16, seed);
            let shade = 0.58 + 0.42 * pillow;
            let r = (158.0 + (n - 0.5) * 22.0 - weave) * shade;
            let g = (142.0 + (n - 0.5) * 20.0 - weave) * shade;
            let b = (110.0 + (n - 0.5) * 16.0 - weave) * shade;
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_rusted_metal(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n = fbm(x as f32 / 14.0, y as f32 / 14.0, 9, seed);
            let rust = fbm(x as f32 / 9.0, y as f32 / 9.0, 14, seed + 55);
            if rust > 0.52 {
                let r = 122.0 + (n - 0.5) * 32.0;
                let g = 66.0 + (n - 0.5) * 22.0;
                let b = 42.0 + (n - 0.5) * 14.0;
                px(&mut buf, x, y, r, g, b);
            } else {
                let v = 86.0 + (n - 0.5) * 28.0;
                px(&mut buf, x, y, v, v * 0.96, v * 0.92);
            }
        }
    }
    buf
}

fn gen_fabric(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let weave = if (x + y) % 4 == 0 { 6.0 } else { -3.0 };
            let n = fbm(x as f32 / 12.0, y as f32 / 12.0, 10, seed);
            let r = 74.0 + (n - 0.5) * 24.0 + weave;
            let g = 80.0 + (n - 0.5) * 24.0 + weave;
            let b = 68.0 + (n - 0.5) * 18.0 + weave;
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}
