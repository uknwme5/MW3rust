//! Data-driven weapon arsenal, ballistics, range falloff, cover penetration,
//! rocket/frag/smoke arcs, and blast destruction.

use crate::map::{Map, Material};
use crate::math::{clamp, Aabb, Rng, Vec3};

pub const GRAVITY: f32 = 9.81;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    M4a1,
    Acr,
    Shotgun,
    Rpg,
}

impl WeaponKind {
    pub const ALL: [Self; 4] = [Self::M4a1, Self::Acr, Self::Shotgun, Self::Rpg];

    pub fn next(self) -> Self {
        match self {
            Self::M4a1 => Self::Acr,
            Self::Acr => Self::Shotgun,
            Self::Shotgun => Self::Rpg,
            Self::Rpg => Self::M4a1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::M4a1 => "M4A1 CARBINE",
            Self::Acr => "ACR 6.8",
            Self::Shotgun => "M870 BREACHER",
            Self::Rpg => "RPG-7 LAUNCHER",
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::M4a1 => "M4A1",
            Self::Acr => "ACR",
            Self::Shotgun => "M870",
            Self::Rpg => "RPG",
        }
    }

    pub fn spec(self) -> WeaponSpec {
        match self {
            Self::M4a1 => WeaponSpec {
                mag_size: 30,
                max_reserve: 180,
                fire_interval: 0.088,
                reload_time: 1.50,
                damage: 30.0,
                eff_range: 34.0,
                pellets: 1,
                spread_hip: 0.020,
                spread_ads: 0.0045,
                muzzle_speed: 98.0,
                gravity_scale: 1.0,
                recoil_pitch: 0.017,
                recoil_yaw: 0.009,
                knockback: 2.0,
                ads_fov_deg: 46.0,
                ads_sens_mult: 0.72,
                move_speed_mult: 1.0,
                automatic: true,
                max_penetrations: 2,
            },
            Self::Acr => WeaponSpec {
                mag_size: 30,
                max_reserve: 150,
                fire_interval: 0.105,
                reload_time: 1.42,
                damage: 36.0,
                eff_range: 44.0,
                pellets: 1,
                spread_hip: 0.014,
                spread_ads: 0.0025,
                muzzle_speed: 108.0,
                gravity_scale: 0.85,
                recoil_pitch: 0.011,
                recoil_yaw: 0.005,
                knockback: 2.6,
                ads_fov_deg: 40.0,
                ads_sens_mult: 0.65,
                move_speed_mult: 0.96,
                automatic: true,
                max_penetrations: 2,
            },
            Self::Shotgun => WeaponSpec {
                mag_size: 8,
                max_reserve: 40,
                fire_interval: 0.64,
                reload_time: 1.85,
                damage: 20.0,
                eff_range: 14.0,
                pellets: 8,
                spread_hip: 0.072,
                spread_ads: 0.044,
                muzzle_speed: 78.0,
                gravity_scale: 1.0,
                recoil_pitch: 0.068,
                recoil_yaw: 0.022,
                knockback: 8.5,
                ads_fov_deg: 55.0,
                ads_sens_mult: 0.80,
                move_speed_mult: 0.98,
                automatic: false,
                max_penetrations: 1,
            },
            Self::Rpg => WeaponSpec {
                mag_size: 1,
                max_reserve: 5,
                fire_interval: 0.92,
                reload_time: 2.20,
                damage: 155.0,
                eff_range: 52.0,
                pellets: 1,
                spread_hip: 0.008,
                spread_ads: 0.003,
                muzzle_speed: 29.0,
                gravity_scale: 0.40,
                recoil_pitch: 0.085,
                recoil_yaw: 0.015,
                knockback: 16.0,
                ads_fov_deg: 48.0,
                ads_sens_mult: 0.68,
                move_speed_mult: 0.84,
                automatic: false,
                max_penetrations: 0,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponSpec {
    pub mag_size: i32,
    pub max_reserve: i32,
    pub fire_interval: f32,
    pub reload_time: f32,
    pub damage: f32,
    pub eff_range: f32,
    pub pellets: usize,
    pub spread_hip: f32,
    pub spread_ads: f32,
    pub muzzle_speed: f32,
    pub gravity_scale: f32,
    pub recoil_pitch: f32,
    pub recoil_yaw: f32,
    pub knockback: f32,
    pub ads_fov_deg: f32,
    pub ads_sens_mult: f32,
    pub move_speed_mult: f32,
    pub automatic: bool,
    pub max_penetrations: u8,
}

/// Apply distance-based damage falloff beyond weapon's effective range.
pub fn range_damage_mult(distance: f32, eff_range: f32) -> f32 {
    if distance <= eff_range {
        1.0
    } else {
        let over = (distance - eff_range) / eff_range.max(4.0);
        clamp(1.0 - over * 0.45, 0.42, 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponState {
    pub mag: i32,
    pub reserve: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct Loadout {
    pub active: WeaponKind,
    pub states: [WeaponState; 4],
    pub frags: i32,
    pub tacticals: i32,
    pub fire_cd: f32,
    pub reload_timer: f32,
    pub reload_total: f32,
    pub switch_timer: f32,
    pub trigger_latched: bool,
}

impl Default for Loadout {
    fn default() -> Self {
        Self::new(WeaponKind::M4a1)
    }
}

impl Loadout {
    pub fn new(primary: WeaponKind) -> Self {
        Self {
            active: primary,
            states: [
                WeaponState {
                    mag: 30,
                    reserve: 150,
                },
                WeaponState {
                    mag: 30,
                    reserve: 120,
                },
                WeaponState {
                    mag: 8,
                    reserve: 32,
                },
                WeaponState { mag: 1, reserve: 4 },
            ],
            frags: 3,
            tacticals: 2,
            fire_cd: 0.0,
            reload_timer: 0.0,
            reload_total: 1.0,
            switch_timer: 0.0,
            trigger_latched: false,
        }
    }

    pub fn idx(kind: WeaponKind) -> usize {
        match kind {
            WeaponKind::M4a1 => 0,
            WeaponKind::Acr => 1,
            WeaponKind::Shotgun => 2,
            WeaponKind::Rpg => 3,
        }
    }

    pub fn current(&self) -> WeaponState {
        self.states[Self::idx(self.active)]
    }

    pub fn current_mut(&mut self) -> &mut WeaponState {
        &mut self.states[Self::idx(self.active)]
    }

    pub fn is_reloading(&self) -> bool {
        self.reload_timer > 0.0
    }

    pub fn reload_progress(&self) -> f32 {
        if self.reload_timer <= 0.0 || self.reload_total <= 0.0 {
            0.0
        } else {
            clamp(1.0 - self.reload_timer / self.reload_total, 0.0, 1.0)
        }
    }

    pub fn start_reload(&mut self) -> bool {
        if self.reload_timer > 0.0 {
            return false;
        }
        let spec = self.active.spec();
        let st = self.current();
        if st.mag >= spec.mag_size || st.reserve <= 0 {
            return false;
        }
        self.reload_timer = spec.reload_time;
        self.reload_total = spec.reload_time;
        true
    }

    pub fn switch_next(&mut self) {
        self.active = self.active.next();
        self.reload_timer = 0.0;
        self.switch_timer = 0.24;
        self.fire_cd = 0.18;
        self.trigger_latched = false;
    }

    pub fn select(&mut self, kind: WeaponKind) {
        if self.active != kind {
            self.active = kind;
            self.reload_timer = 0.0;
            self.switch_timer = 0.24;
            self.fire_cd = 0.18;
            self.trigger_latched = false;
        }
    }

    pub fn resupply_checkpoint(&mut self) {
        self.states[0].reserve = (self.states[0].reserve + 60).min(180);
        self.states[1].reserve = (self.states[1].reserve + 45).min(150);
        self.states[2].reserve = (self.states[2].reserve + 12).min(40);
        self.states[3].reserve = (self.states[3].reserve + 1).min(5);
        self.frags = (self.frags + 1).min(5);
        self.tacticals = (self.tacticals + 1).min(3);
    }

    /// Tick timers; returns true if reload completed this frame.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.fire_cd > 0.0 {
            self.fire_cd = (self.fire_cd - dt).max(0.0);
        }
        if self.switch_timer > 0.0 {
            self.switch_timer = (self.switch_timer - dt).max(0.0);
        }
        if self.reload_timer > 0.0 {
            self.reload_timer -= dt;
            if self.reload_timer <= 0.0 {
                self.reload_timer = 0.0;
                let spec = self.active.spec();
                let st = self.current_mut();
                let need = spec.mag_size - st.mag;
                let take = need.min(st.reserve);
                st.mag += take;
                st.reserve -= take;
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    Bullet,
    Rocket,
    Frag,
    Smoke,
}

#[derive(Clone, Debug)]
pub struct Projectile {
    pub kind: ProjectileKind,
    pub from_player: bool,
    pub weapon: WeaponKind,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub origin_pos: Vec3,
    pub vel: Vec3,
    pub damage: f32,
    pub knockback: f32,
    pub gravity_scale: f32,
    pub life: f32,
    pub penetrations_left: u8,
    pub last_hit_block: usize,
    pub blast_radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct TargetHitbox {
    pub id: usize,
    pub body: Aabb,
    pub head: Aabb,
}

#[derive(Clone, Debug)]
pub enum StepEvent {
    Impact {
        pos: Vec3,
        normal: Vec3,
        mat: Material,
        penetrated: bool,
    },
    TargetHit {
        target_id: usize,
        pos: Vec3,
        damage: f32,
        headshot: bool,
        knockback: Vec3,
        from_player: bool,
        weapon: WeaponKind,
        source_pos: Vec3,
    },
    BlockDestroyed {
        pos: Vec3,
        mat: Material,
        is_breach_gate: bool,
    },
    Explosion {
        pos: Vec3,
        radius: f32,
        damage: f32,
        from_player: bool,
        source_tag: &'static str,
        destroyed_blocks: Vec<(Vec3, Vec3, Material, bool)>,
    },
    SmokeDeploy {
        pos: Vec3,
    },
    FragBounce {
        pos: Vec3,
    },
}

pub fn apply_spread(dir: Vec3, spread_rad: f32, rng: &mut Rng) -> Vec3 {
    if spread_rad <= 0.0 {
        return dir.normalize_or_zero();
    }
    let up = if dir.y.abs() > 0.92 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::UP
    };
    let right = dir.cross(up).normalize_or_zero();
    let true_up = right.cross(dir).normalize_or_zero();
    let angle = rng.range(0.0, std::f32::consts::TAU);
    let mag = rng.next_f32().sqrt() * spread_rad;
    (dir + right * (angle.cos() * mag) + true_up * (angle.sin() * mag)).normalize_or_zero()
}

pub fn step_projectile(
    p: &mut Projectile,
    dt: f32,
    map: &mut Map,
    targets: &[TargetHitbox],
    events: &mut Vec<StepEvent>,
) -> bool {
    p.prev_pos = p.pos;
    p.life -= dt;

    match p.kind {
        ProjectileKind::Bullet => {
            if p.life <= 0.0 {
                return false;
            }
            let g = Vec3::new(0.0, -GRAVITY * p.gravity_scale, 0.0);
            let next_pos = p.pos + p.vel * dt + g * (0.5 * dt * dt);
            p.vel += g * dt;

            let seg = next_pos - p.pos;
            let seg_len = seg.len();
            if seg_len < 1e-6 {
                return true;
            }
            let dir = seg * (1.0 / seg_len);
            let world_hits = map.raycast_all(p.pos, dir, seg_len);

            let mut target_hit: Option<(f32, usize, bool)> = None;
            for t in targets {
                if let Some((th, _, _)) = t.head.intersect_segment(p.pos, dir, seg_len) {
                    if target_hit.map_or(true, |(best, _, _)| th < best) {
                        target_hit = Some((th, t.id, true));
                    }
                }
                if let Some((tb, _, _)) = t.body.intersect_segment(p.pos, dir, seg_len) {
                    if target_hit.map_or(true, |(best, _, _)| tb < best) {
                        target_hit = Some((tb, t.id, false));
                    }
                }
            }

            for wh in world_hits {
                if wh.block_index == p.last_hit_block && wh.block_index != usize::MAX {
                    continue;
                }
                if let Some((tt, tid, headshot)) = target_hit {
                    if tt <= wh.t {
                        let hit_pos = p.pos + dir * tt;
                        let dist = (hit_pos - p.origin_pos).len();
                        let mult = range_damage_mult(dist, p.weapon.spec().eff_range);
                        let dmg = p.damage * mult * if headshot { 1.85 } else { 1.0 };
                        let kb = dir.horizontal_xz().normalize_or_zero() * p.knockback
                            + Vec3::new(0.0, p.knockback * 0.14, 0.0);
                        events.push(StepEvent::TargetHit {
                            target_id: tid,
                            pos: hit_pos,
                            damage: dmg,
                            headshot,
                            knockback: kb,
                            from_player: p.from_player,
                            weapon: p.weapon,
                            source_pos: p.origin_pos,
                        });
                        p.pos = hit_pos;
                        return false;
                    }
                }

                if wh.block_index != usize::MAX {
                    let block_dmg = match wh.mat {
                        Material::Door => p.damage * 1.15,
                        Material::BreachPanel => p.damage * 0.30,
                        _ => 0.0,
                    };
                    if block_dmg > 0.0 {
                        if let Some((c, mat, gate)) = map.damage_block(wh.block_index, block_dmg) {
                            events.push(StepEvent::BlockDestroyed {
                                pos: c,
                                mat,
                                is_breach_gate: gate,
                            });
                        }
                    }
                }

                if wh.mat.penetrable() && p.penetrations_left > 0 {
                    let factor = wh.mat.penetration_factor();
                    p.damage *= factor;
                    p.vel = p.vel * (0.78 + 0.12 * factor);
                    p.penetrations_left -= 1;
                    p.last_hit_block = wh.block_index;
                    events.push(StepEvent::Impact {
                        pos: wh.point,
                        normal: wh.normal,
                        mat: wh.mat,
                        penetrated: true,
                    });
                } else {
                    events.push(StepEvent::Impact {
                        pos: wh.point,
                        normal: wh.normal,
                        mat: wh.mat,
                        penetrated: false,
                    });
                    p.pos = wh.point;
                    return false;
                }
            }

            if let Some((tt, tid, headshot)) = target_hit {
                let hit_pos = p.pos + dir * tt;
                let dist = (hit_pos - p.origin_pos).len();
                let mult = range_damage_mult(dist, p.weapon.spec().eff_range);
                let dmg = p.damage * mult * if headshot { 1.85 } else { 1.0 };
                let kb = dir.horizontal_xz().normalize_or_zero() * p.knockback
                    + Vec3::new(0.0, p.knockback * 0.14, 0.0);
                events.push(StepEvent::TargetHit {
                    target_id: tid,
                    pos: hit_pos,
                    damage: dmg,
                    headshot,
                    knockback: kb,
                    from_player: p.from_player,
                    weapon: p.weapon,
                    source_pos: p.origin_pos,
                });
                p.pos = hit_pos;
                return false;
            }

            p.pos = next_pos;
            true
        }
        ProjectileKind::Rocket => {
            let g = Vec3::new(0.0, -GRAVITY * p.gravity_scale, 0.0);
            let next_pos = p.pos + p.vel * dt + g * (0.5 * dt * dt);
            p.vel += g * dt;
            let seg = next_pos - p.pos;
            let seg_len = seg.len();
            let dir = if seg_len > 1e-6 {
                seg * (1.0 / seg_len)
            } else {
                Vec3::new(0.0, 0.0, -1.0)
            };

            let mut detonate_pos: Option<Vec3> = None;
            if seg_len > 1e-6 {
                if let Some(wh) = map.raycast_closest(p.pos, dir, seg_len) {
                    detonate_pos = Some(wh.point + wh.normal * 0.12);
                }
                for t in targets {
                    if let Some((tb, _, _)) = t.body.intersect_segment(p.pos, dir, seg_len) {
                        if detonate_pos.map_or(true, |dp| (dp - p.pos).len() > tb) {
                            detonate_pos = Some(p.pos + dir * tb);
                        }
                    }
                }
            }
            if p.life <= 0.0 {
                detonate_pos = Some(next_pos);
            }
            if let Some(center) = detonate_pos {
                let destroyed = map.blast_destructibles(center, p.blast_radius);
                events.push(StepEvent::Explosion {
                    pos: center,
                    radius: p.blast_radius,
                    damage: p.damage,
                    from_player: p.from_player,
                    source_tag: "RPG",
                    destroyed_blocks: destroyed,
                });
                p.pos = center;
                return false;
            }
            p.pos = next_pos;
            true
        }
        ProjectileKind::Frag | ProjectileKind::Smoke => {
            let g = Vec3::new(0.0, -GRAVITY * 1.15, 0.0);
            let next_pos = p.pos + p.vel * dt + g * (0.5 * dt * dt);
            p.vel += g * dt;
            let seg = next_pos - p.pos;
            let seg_len = seg.len();
            if seg_len > 1e-6 {
                let dir = seg * (1.0 / seg_len);
                if let Some(wh) = map.raycast_closest(p.pos, dir, seg_len + 0.08) {
                    p.pos = wh.point + wh.normal * 0.10;
                    let vn = p.vel.dot(wh.normal);
                    if vn < 0.0 {
                        p.vel -= wh.normal * (vn * 1.48);
                        p.vel = p.vel * 0.62;
                        if p.vel.len() > 1.8 {
                            events.push(StepEvent::FragBounce { pos: p.pos });
                        }
                    }
                } else {
                    p.pos = next_pos;
                }
            } else {
                p.pos = next_pos;
            }
            if p.pos.y < 0.09 {
                p.pos.y = 0.09;
                if p.vel.y < -0.5 {
                    p.vel.y = -p.vel.y * 0.42;
                    p.vel.x *= 0.72;
                    p.vel.z *= 0.72;
                } else {
                    p.vel.y = 0.0;
                    p.vel.x *= 0.85;
                    p.vel.z *= 0.85;
                }
            }
            if p.life <= 0.0 {
                let center = p.pos + Vec3::new(0.0, 0.25, 0.0);
                if p.kind == ProjectileKind::Smoke {
                    events.push(StepEvent::SmokeDeploy { pos: center });
                } else {
                    let destroyed = map.blast_destructibles(center, p.blast_radius);
                    events.push(StepEvent::Explosion {
                        pos: center,
                        radius: p.blast_radius,
                        damage: p.damage,
                        from_player: p.from_player,
                        source_tag: "FRAG",
                        destroyed_blocks: destroyed,
                    });
                }
                return false;
            }
            true
        }
    }
}

pub fn blast_falloff_damage(center: Vec3, point: Vec3, radius: f32, max_damage: f32) -> f32 {
    let d = (point - center).len();
    if d >= radius || radius <= 1e-4 {
        0.0
    } else {
        let f = 1.0 - (d / radius);
        max_damage * (0.28 + 0.72 * f)
    }
}
