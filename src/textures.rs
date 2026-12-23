//! Procedural RGBA8 texture generator (zero external image files).

use crate::math::Rng;

pub const TEX_SIZE: usize = 64;
pub const TEX_COUNT: usize = 7;

/// Generated textures indexed by `Material::tex_id()`.
/// 0: Concrete, 1: HouseWall, 2: Wood, 3: Door, 4: BreachPanel, 5: Ground, 6: Metal.
pub fn generate_all() -> Vec<Vec<u8>> {
    vec![
        gen_concrete(101),
        gen_house_wall(202),
        gen_wood_crate(303),
        gen_wood_door(404),
        gen_breach_panel(505),
        gen_ground(606),
        gen_metal(707),
    ]
}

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

fn gen_concrete(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let n1 = value_noise(x as f32 / 8.0, y as f32 / 8.0, 8, seed);
            let n2 = value_noise(x as f32 / 2.0, y as f32 / 2.0, 32, seed + 17);
            let speck = hash2(x, y, seed + 91) * 14.0 - 7.0;
            let mut v = 128.0 + (n1 - 0.5) * 44.0 + (n2 - 0.5) * 18.0 + speck;
            // Formwork horizontal panel seams & bolt holes
            if y % 32 == 0 || x % 64 == 0 {
                v -= 28.0;
            }
            if (y % 32 == 6 || y % 32 == 26) && (x % 32 == 6 || x % 32 == 26) {
                v -= 35.0;
            }
            px(&mut buf, x, y, v * 1.01, v * 1.0, v * 0.96);
        }
    }
    buf
}

fn gen_house_wall(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        let grime = (y as f32 / TEX_SIZE as f32).powf(2.4) * 28.0;
        for x in 0..TEX_SIZE {
            let n1 = value_noise(x as f32 / 8.0, y as f32 / 8.0, 8, seed);
            let n2 = hash2(x, y, seed + 33) * 10.0 - 5.0;
            let block_row = y / 16;
            let bx = (x + if block_row % 2 == 0 { 0 } else { 16 }) % 32;
            let seam = if y % 16 == 0 || bx == 0 { 16.0 } else { 0.0 };
            let r = 186.0 + (n1 - 0.5) * 34.0 + n2 - grime - seam;
            let g = 171.0 + (n1 - 0.5) * 30.0 + n2 - grime - seam;
            let b = 144.0 + (n1 - 0.5) * 26.0 + n2 - grime - seam;
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_wood_crate(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    let mut rng = Rng::new(seed as u64);
    for y in 0..TEX_SIZE {
        let plank = y / 16;
        let plank_tint = (hash2(plank, 1, seed) - 0.5) * 18.0;
        for x in 0..TEX_SIZE {
            let grain = value_noise(x as f32 / 16.0, y as f32 / 2.0, 4, seed + 7);
            let fine = rng.range(-4.0, 4.0);
            let mut r = 158.0 + (grain - 0.5) * 38.0 + plank_tint + fine;
            let mut g = 114.0 + (grain - 0.5) * 30.0 + plank_tint * 0.8 + fine;
            let mut b = 68.0 + (grain - 0.5) * 20.0 + plank_tint * 0.5 + fine;

            // Plank horizontal seam
            if y % 16 == 0 {
                r -= 46.0;
                g -= 38.0;
                b -= 26.0;
            }
            // Crate outer wooden border frame & diagonal X brace
            let border = x < 7 || x >= TEX_SIZE - 7 || y < 7 || y >= TEX_SIZE - 7;
            let diag1 = ((x as i32) - (y as i32)).abs() <= 4;
            let diag2 = ((x as i32) + (y as i32) - (TEX_SIZE as i32 - 1)).abs() <= 4;
            if border || diag1 || diag2 {
                r = r * 0.78 + 20.0;
                g = g * 0.74 + 14.0;
                b = b * 0.68 + 8.0;
                if x == 7 || x == TEX_SIZE - 8 || y == 7 || y == TEX_SIZE - 8 {
                    r -= 32.0;
                    g -= 24.0;
                    b -= 16.0;
                }
            }
            // Nails in corners
            if (x == 3 || x == TEX_SIZE - 4) && (y == 3 || y == TEX_SIZE - 4 || y == 20 || y == 44) {
                r = 45.0;
                g = 42.0;
                b = 40.0;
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
            let grain = value_noise(x as f32 / 3.0, y as f32 / 14.0, 20, seed);
            let mut r = 132.0 + (grain - 0.5) * 34.0;
            let mut g = 86.0 + (grain - 0.5) * 24.0;
            let mut b = 52.0 + (grain - 0.5) * 16.0;

            // Vertical frame stiles and recessed panels
            let outer = x < 6 || x >= TEX_SIZE - 6 || y < 5 || y >= TEX_SIZE - 5;
            let mid_rail = (28..35).contains(&y);
            let in_upper = (10..24).contains(&y) && (12..TEX_SIZE - 12).contains(&x);
            let in_lower = (39..55).contains(&y) && (12..TEX_SIZE - 12).contains(&x);

            if outer || mid_rail {
                r -= 16.0;
                g -= 12.0;
                b -= 8.0;
            } else if in_upper || in_lower {
                let edge_top = y == 10 || y == 39;
                let edge_bot = y == 23 || y == 54;
                if edge_top {
                    r -= 32.0;
                    g -= 24.0;
                    b -= 16.0;
                } else if edge_bot {
                    r += 18.0;
                    g += 12.0;
                    b += 8.0;
                } else {
                    r -= 10.0;
                    g -= 8.0;
                    b -= 5.0;
                }
            }
            // Brass handle
            if (50..57).contains(&x) && (30..34).contains(&y) {
                r = 212.0;
                g = 178.0;
                b = 84.0;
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
            let n = value_noise(x as f32 / 6.0, y as f32 / 6.0, 10, seed);
            let mut r = 166.0 + (n - 0.5) * 30.0;
            let mut g = 132.0 + (n - 0.5) * 26.0;
            let mut b = 86.0 + (n - 0.5) * 20.0;

            // Vertical plywood board seams
            if x % 16 == 0 {
                r -= 28.0;
                g -= 24.0;
                b -= 18.0;
            }

            // Bold amber/dark tactical warning border
            let border = x < 6 || x >= TEX_SIZE - 6 || y < 6 || y >= TEX_SIZE - 6;
            if border {
                if ((x + y) / 6) % 2 == 0 {
                    r = 228.0;
                    g = 162.0;
                    b = 34.0;
                } else {
                    r = 42.0;
                    g = 38.0;
                    b = 32.0;
                }
            } else {
                // High-contrast stenciled red/amber breach "X" mark
                let d1 = ((x as i32) - (y as i32)).abs();
                let d2 = ((x as i32) + (y as i32) - (TEX_SIZE as i32 - 1)).abs();
                let in_x_zone = (14..TEX_SIZE - 14).contains(&x) && (14..TEX_SIZE - 14).contains(&y);
                if in_x_zone && (d1 <= 3 || d2 <= 3) {
                    r = 226.0;
                    g = 88.0;
                    b = 34.0;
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
            let n1 = value_noise(x as f32 / 8.0, y as f32 / 8.0, 8, seed);
            let n2 = value_noise(x as f32 / 2.0, y as f32 / 2.0, 32, seed + 51);
            let grit = hash2(x, y, seed + 123) * 16.0 - 8.0;
            let mut r = 104.0 + (n1 - 0.5) * 28.0 + (n2 - 0.5) * 14.0 + grit;
            let mut g = 101.0 + (n1 - 0.5) * 26.0 + (n2 - 0.5) * 14.0 + grit;
            let mut b = 92.0 + (n1 - 0.5) * 22.0 + (n2 - 0.5) * 12.0 + grit;
            // Subtle expansion tile grid
            if x == 0 || y == 0 || x == 32 || y == 32 {
                r -= 20.0;
                g -= 20.0;
                b -= 18.0;
            }
            px(&mut buf, x, y, r, g, b);
        }
    }
    buf
}

fn gen_metal(seed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; TEX_SIZE * TEX_SIZE * 4];
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let streak = value_noise(x as f32 / 2.0, y as f32 / 10.0, 16, seed);
            let mut v = 132.0 + (streak - 0.5) * 32.0;
            if y % 8 < 2 {
                v -= 18.0;
            }
            if y % 32 == 4 && x % 16 == 4 {
                v += 28.0;
            }
            let rust = value_noise(x as f32 / 6.0, y as f32 / 6.0, 10, seed + 77);
            let rr = if rust > 0.72 { 24.0 } else { 0.0 };
            px(&mut buf, x, y, v + rr, v * 0.99, v * 0.96 - rr * 0.4);
        }
    }
    buf
}
