//! 12-state tactical Enemy AI with zone activation, alert squad communication,
//! cover selection, flanking, skeletal animation blend states, and elimination fall.

use crate::ballistics::TargetHitbox;
use crate::map::Map;
use crate::math::{clamp, lerp, wrap_angle, Aabb, Rng, Vec3};

pub const BOT_RADIUS: f32 = 0.38;
pub const BOT_HEIGHT: f32 = 1.78;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotState {
    Idle,
    Patrol,
    Alert,
    Detect,
    Investigate,
    TakeCover,
    Aim,
    Attack,
    Reload,
    Search,
    Flinch,
    Eliminated,
}

#[derive(Clone, Debug)]
pub struct Bot {
    pub id: usize,
    pub zone: u8, // 1..=4
    pub callsign: &'static str,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub state: BotState,
    pub state_timer: f32,
    pub target_pos: Vec3,
    pub fire_cd: f32,
    pub ammo: i32,
    pub muzzle_flash: f32,
    pub hit_flash: f32,
    pub flinch_timer: f32,
    pub walk_phase: f32,
    pub move_blend: f32, // 0 idle, 0.5 walk, 1.0 run
    pub crouch_blend: f32,
    pub aim_blend: f32,
    pub death_anim: f32, // 0 standing -> 1 fallen on ground
    pub reaction_timer: f32,
    pub burst_left: i32,
    pub flank_sign: f32,
    pub last_seen_player: Vec3,
    pub alerted: bool,
    pub is_uav_marked: bool,
}

const CALLSIGNS: [&str; 12] = [
    "VOLK-1", "RAVEN-2", "VIPER-3", "ROOK-4", "JACKAL-5", "WOLF-6", "IRON-7", "COBRA-8",
    "NOMAD-9", "SABER-10", "KILO-11", "HAWK-12",
];

impl Bot {
    pub fn spawn(id: usize, zone: u8, pos: Vec3, rng: &mut Rng) -> Self {
        let max_hp = match zone {
            1 => 76.0,
            2 => 88.0,
            3 => 96.0,
            _ => 102.0,
        };
        Self {
            id,
            zone: zone.clamp(1, 4),
            callsign: CALLSIGNS[id % CALLSIGNS.len()],
            pos,
            vel: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            hp: max_hp,
            max_hp,
            alive: true,
            state: BotState::Patrol,
            state_timer: rng.range(0.8, 2.2),
            target_pos: pos,
            fire_cd: rng.range(0.45, 1.05),
            ammo: 18,
            muzzle_flash: 0.0,
            hit_flash: 0.0,
            flinch_timer: 0.0,
            walk_phase: rng.range(0.0, 6.28),
            move_blend: 0.0,
            crouch_blend: 0.0,
            aim_blend: 0.0,
            death_anim: 0.0,
            reaction_timer: 0.34,
            burst_left: 0,
            flank_sign: if rng.next_f32() < 0.5 { -1.0 } else { 1.0 },
            last_seen_player: pos,
            alerted: false,
            is_uav_marked: false,
        }
    }

    pub fn eye_pos(&self) -> Vec3 {
        let h = lerp(1.54, 1.10, self.crouch_blend);
        self.pos + Vec3::new(0.0, h, 0.0)
    }

    pub fn hitbox(&self) -> TargetHitbox {
        let h = lerp(BOT_HEIGHT, 1.24, self.crouch_blend);
        let head_min_y = h - 0.38;
        let body = Aabb::new(
            self.pos + Vec3::new(-0.34, 0.0, -0.34),
            self.pos + Vec3::new(0.34, head_min_y, 0.34),
        );
        let head = Aabb::new(
            self.pos + Vec3::new(-0.20, head_min_y, -0.20),
            self.pos + Vec3::new(0.20, h, 0.20),
        );
        TargetHitbox {
            id: self.id,
            body,
            head,
        }
    }

    pub fn on_damaged(&mut self, dmg: f32, knockback: Vec3) -> bool {
        if !self.alive {
            return false;
        }
        self.hp -= dmg;
        self.hit_flash = 0.14;
        self.vel += knockback;
        self.alerted = true;
        if self.hp <= 0.0 {
            self.hp = 0.0;
            self.alive = false;
            self.state = BotState::Eliminated;
            self.death_anim = 0.02;
            return true;
        } else {
            self.flinch_timer = 0.20;
            self.state = BotState::Flinch;
            self.state_timer = 0.22;
            false
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BotShot {
    pub origin: Vec3,
    pub dir: Vec3,
    pub damage: f32,
}

/// Alert nearby living squadmates in the same zone when one spots or takes fire from the player.
pub fn alert_squad(bots: &mut [Bot], zone: u8, last_seen: Vec3) {
    for b in bots {
        if b.alive && b.zone == zone && !b.alerted {
            b.alerted = true;
            b.last_seen_player = last_seen;
            if matches!(b.state, BotState::Idle | BotState::Patrol) {
                b.state = BotState::Alert;
                b.state_timer = 0.65;
            }
        }
    }
}

pub fn update_bot(
    bot: &mut Bot,
    dt: f32,
    player_eye: Vec3,
    player_pos: Vec3,
    map: &Map,
    rng: &mut Rng,
) -> (Option<BotShot>, bool) {
    if !bot.alive {
        bot.state = BotState::Eliminated;
        bot.death_anim = (bot.death_anim + dt * 2.2).min(1.0);
        return (None, false);
    }

    bot.muzzle_flash = (bot.muzzle_flash - dt).max(0.0);
    bot.hit_flash = (bot.hit_flash - dt).max(0.0);
    bot.flinch_timer = (bot.flinch_timer - dt).max(0.0);
    bot.fire_cd = (bot.fire_cd - dt).max(0.0);
    bot.state_timer -= dt;

    let z_idx = (bot.zone.saturating_sub(1) as usize).min(3);
    let patrols = &map.patrol_points[z_idx];
    let covers = &map.cover_points[z_idx];

    let dist = bot.pos.xz_dist(player_pos);
    // Distance-aware performance optimization for far-off inactive units
    if dist > 48.0 {
        bot.move_blend = lerp(bot.move_blend, 0.0, (dt * 4.0).min(1.0));
        return (None, false);
    }

    let eye = bot.eye_pos();
    let to_player = player_eye - eye;
    let has_los = dist < 34.0 && map.has_line_of_sight(eye, player_eye);
    let mut just_alerted = false;

    if has_los {
        if !bot.alerted {
            bot.alerted = true;
            just_alerted = true;
        }
        bot.last_seen_player = player_pos;
    }

    // 12-state tactical FSM transitions
    match bot.state {
        BotState::Eliminated => return (None, false),
        BotState::Flinch => {
            if bot.state_timer <= 0.0 {
                bot.state = if bot.hp < bot.max_hp * 0.42 {
                    bot.target_pos = pick_cover(bot.pos, player_pos, covers, map, rng);
                    bot.state_timer = rng.range(1.8, 3.0);
                    BotState::TakeCover
                } else if has_los {
                    bot.state_timer = rng.range(1.2, 2.4);
                    BotState::Attack
                } else {
                    bot.state_timer = 1.6;
                    BotState::Investigate
                };
            }
        }
        BotState::Reload => {
            if bot.state_timer <= 0.0 {
                bot.ammo = 18;
                bot.state = if has_los {
                    bot.state_timer = 0.45;
                    BotState::Aim
                } else {
                    bot.state_timer = 2.0;
                    BotState::Search
                };
            }
        }
        _ if bot.ammo <= 0 => {
            bot.state = BotState::Reload;
            bot.state_timer = 1.75;
            bot.target_pos = pick_cover(bot.pos, player_pos, covers, map, rng);
        }
        BotState::Idle => {
            if has_los {
                bot.state = BotState::Detect;
                bot.state_timer = 0.32;
            } else if bot.state_timer <= 0.0 {
                bot.state = BotState::Patrol;
                bot.state_timer = rng.range(2.0, 4.0);
                if !patrols.is_empty() {
                    bot.target_pos = patrols[rng.usize(patrols.len())];
                }
            }
        }
        BotState::Patrol => {
            if has_los {
                bot.state = BotState::Detect;
                bot.state_timer = 0.28;
            } else if bot.alerted {
                bot.state = BotState::Alert;
                bot.state_timer = 0.5;
            } else if bot.state_timer <= 0.0 && !patrols.is_empty() {
                bot.target_pos = patrols[rng.usize(patrols.len())];
                bot.state_timer = rng.range(2.2, 4.2);
            }
        }
        BotState::Alert => {
            if has_los {
                bot.state = BotState::Aim;
                bot.state_timer = 0.38;
                bot.reaction_timer = 0.26;
            } else if bot.state_timer <= 0.0 {
                bot.state = BotState::Investigate;
                bot.target_pos = bot.last_seen_player;
                bot.state_timer = rng.range(2.0, 3.6);
            }
        }
        BotState::Detect => {
            if !has_los {
                bot.state = BotState::Search;
                bot.state_timer = 2.0;
            } else if bot.state_timer <= 0.0 {
                bot.state = if rng.next_f32() < 0.35 {
                    bot.target_pos = pick_cover(bot.pos, player_pos, covers, map, rng);
                    bot.state_timer = rng.range(1.6, 2.8);
                    BotState::TakeCover
                } else {
                    bot.state_timer = 0.35;
                    BotState::Aim
                };
            }
        }
        BotState::Investigate => {
            if has_los {
                bot.state = BotState::Aim;
                bot.state_timer = 0.32;
            } else if bot.state_timer <= 0.0 || bot.pos.xz_dist(bot.target_pos) < 1.5 {
                bot.state = BotState::Search;
                bot.state_timer = rng.range(2.0, 3.4);
            }
        }
        BotState::TakeCover => {
            if bot.state_timer <= 0.0 || bot.pos.xz_dist(bot.target_pos) < 0.9 {
                bot.state = if has_los {
                    bot.state_timer = rng.range(1.5, 2.6);
                    BotState::Attack
                } else {
                    bot.state_timer = rng.range(1.6, 2.8);
                    BotState::Search
                };
            }
        }
        BotState::Aim => {
            if !has_los {
                bot.state = BotState::Investigate;
                bot.target_pos = bot.last_seen_player;
                bot.state_timer = 2.2;
            } else if bot.state_timer <= 0.0 {
                bot.state = BotState::Attack;
                bot.state_timer = rng.range(1.8, 3.2);
            }
        }
        BotState::Attack => {
            if !has_los {
                bot.state = BotState::Investigate;
                bot.target_pos = bot.last_seen_player;
                bot.state_timer = 2.4;
            } else if bot.state_timer <= 0.0 {
                let r = rng.next_f32();
                if r < 0.42 {
                    bot.target_pos = pick_cover(bot.pos, player_pos, covers, map, rng);
                    bot.state = BotState::TakeCover;
                    bot.state_timer = rng.range(1.8, 3.0);
                } else {
                    bot.flank_sign = -bot.flank_sign;
                    bot.state_timer = rng.range(1.5, 2.6);
                }
            }
        }
        BotState::Search => {
            if has_los {
                bot.state = BotState::Aim;
                bot.state_timer = 0.30;
            } else if bot.state_timer <= 0.0 {
                bot.state = BotState::Patrol;
                bot.state_timer = rng.range(2.2, 4.0);
                if !patrols.is_empty() {
                    bot.target_pos = patrols[rng.usize(patrols.len())];
                }
            }
        }
    }

    // Desired velocity & crouch/aim animation blending
    let base_speed = 2.95 + (bot.zone as f32) * 0.16;
    let (move_dir, desired_speed, target_crouch, target_aim) = match bot.state {
        BotState::Idle | BotState::Detect => (Vec3::ZERO, 0.0, 0.0, 0.5),
        BotState::Patrol => {
            let d = (bot.target_pos - bot.pos).horizontal_xz();
            if d.len() < 1.0 && !patrols.is_empty() {
                bot.target_pos = patrols[rng.usize(patrols.len())];
            }
            (d, base_speed * 0.65, 0.0, 0.0)
        }
        BotState::Alert | BotState::Search => {
            let d = (bot.last_seen_player - bot.pos).horizontal_xz();
            let s = Vec3::new(-d.z * bot.flank_sign, 0.0, d.x * bot.flank_sign);
            (s, base_speed * 0.55, 0.0, 0.7)
        }
        BotState::Investigate => (
            (bot.target_pos - bot.pos).horizontal_xz(),
            base_speed * 0.85,
            0.0,
            0.6,
        ),
        BotState::TakeCover => {
            let d = (bot.target_pos - bot.pos).horizontal_xz();
            let arrived = d.len() < 0.9;
            (
                if arrived { Vec3::ZERO } else { d },
                base_speed * 1.12,
                if arrived { 1.0 } else { 0.2 },
                0.4,
            )
        }
        BotState::Aim => (Vec3::ZERO, 0.0, 0.25, 1.0),
        BotState::Attack => {
            let to_p = (player_pos - bot.pos).horizontal_xz().normalize_or_zero();
            let strafe = Vec3::new(-to_p.z * bot.flank_sign, 0.0, to_p.x * bot.flank_sign);
            let radial = if dist < 6.0 {
                to_p * -0.5
            } else if dist > 16.0 {
                to_p * 0.55
            } else {
                Vec3::ZERO
            };
            (strafe + radial, base_speed * 0.58, 0.0, 1.0)
        }
        BotState::Reload => {
            let d = (bot.target_pos - bot.pos).horizontal_xz();
            (
                if d.len() < 1.0 { Vec3::ZERO } else { d },
                base_speed * 0.88,
                0.85,
                0.15,
            )
        }
        BotState::Flinch => (Vec3::ZERO, 0.0, 0.35, 0.2),
        BotState::Eliminated => (Vec3::ZERO, 0.0, 0.0, 0.0),
    };

    let move_n = move_dir.normalize_or_zero();
    let steer = move_n * desired_speed;
    let blend = (dt * 7.8).min(1.0);
    bot.vel.x = lerp(bot.vel.x, steer.x, blend);
    bot.vel.z = lerp(bot.vel.z, steer.z, blend);
    bot.vel.y -= 18.0 * dt;

    let before = bot.pos;
    let (resolved, grounded) = map.resolve_cylinder(bot.pos + bot.vel * dt, BOT_RADIUS, BOT_HEIGHT);
    bot.pos = resolved;
    if grounded && bot.vel.y < 0.0 {
        bot.vel.y = 0.0;
    }

    let moved = before.xz_dist(bot.pos);
    if move_n.len_sq() > 0.1 && moved < desired_speed * dt * 0.2 && !patrols.is_empty() {
        bot.flank_sign = -bot.flank_sign;
        bot.target_pos = patrols[rng.usize(patrols.len())];
    }

    bot.walk_phase += moved * 4.4;
    let spd = (bot.vel.x * bot.vel.x + bot.vel.z * bot.vel.z).sqrt();
    bot.move_blend = lerp(bot.move_blend, clamp(spd / base_speed, 0.0, 1.0), (dt * 8.0).min(1.0));
    bot.crouch_blend = lerp(bot.crouch_blend, target_crouch, (dt * 7.0).min(1.0));
    bot.aim_blend = lerp(bot.aim_blend, target_aim, (dt * 9.0).min(1.0));

    let aim_vec = if has_los {
        to_player
    } else if move_n.len_sq() > 0.05 {
        move_n
    } else {
        Vec3::new(-bot.yaw.sin(), 0.0, -bot.yaw.cos())
    };
    let desired_yaw = (-aim_vec.x).atan2(-aim_vec.z);
    let dyaw = wrap_angle(desired_yaw - bot.yaw);
    bot.yaw += clamp(dyaw, -6.5 * dt, 6.5 * dt);
    let horiz = (aim_vec.x * aim_vec.x + aim_vec.z * aim_vec.z)
        .sqrt()
        .max(0.01);
    bot.pitch = clamp(aim_vec.y.atan2(horiz), -0.65, 0.65);

    // Firing only in Aim/Attack states with live LoS
    let can_fire = has_los
        && matches!(bot.state, BotState::Attack | BotState::Aim)
        && bot.ammo > 0
        && bot.flinch_timer <= 0.0;
    if can_fire {
        bot.reaction_timer = (bot.reaction_timer - dt).max(0.0);
        if bot.reaction_timer <= 0.0 && bot.fire_cd <= 0.0 && dyaw.abs() < 0.45 {
            if bot.burst_left <= 0 {
                bot.burst_left = 2 + rng.usize(3) as i32;
            }
            bot.ammo -= 1;
            bot.burst_left -= 1;
            bot.muzzle_flash = 0.085;
            bot.fire_cd = if bot.burst_left > 0 {
                rng.range(0.14, 0.22)
            } else {
                rng.range(0.80, 1.38)
            };
            let spread = (0.068 - (bot.zone as f32) * 0.006).max(0.030);
            let dir = crate::ballistics::apply_spread(to_player.normalize_or_zero(), spread, rng);
            let dmg = 7.2 + (bot.zone as f32) * 1.1;
            return (
                Some(BotShot {
                    origin: eye + dir * 0.55,
                    dir,
                    damage: dmg,
                }),
                just_alerted,
            );
        }
    }

    (None, just_alerted)
}

fn pick_cover(
    bot_pos: Vec3,
    player_pos: Vec3,
    covers: &[Vec3],
    map: &Map,
    rng: &mut Rng,
) -> Vec3 {
    if covers.is_empty() {
        return bot_pos;
    }
    let mut best = covers[rng.usize(covers.len())];
    let mut best_score = f32::NEG_INFINITY;
    for &c in covers {
        let d_bot = c.xz_dist(bot_pos);
        let d_player = c.xz_dist(player_pos);
        let hidden = !map.has_line_of_sight(
            c + Vec3::new(0.0, 1.3, 0.0),
            player_pos + Vec3::new(0.0, 1.5, 0.0),
        );
        let score = if hidden { 8.0 } else { 0.0 } + d_player.min(18.0) * 0.35 - d_bot * 0.45
            + rng.range(0.0, 2.2);
        if score > best_score {
            best_score = score;
            best = c;
        }
    }
    best
}

pub fn separate_bots(bots: &mut [Bot]) {
    let n = bots.len();
    for i in 0..n {
        if !bots[i].alive {
            continue;
        }
        for j in (i + 1)..n {
            if !bots[j].alive {
                continue;
            }
            let d = bots[j].pos - bots[i].pos;
            let dist_sq = d.x * d.x + d.z * d.z;
            let min_d = BOT_RADIUS * 2.1;
            if dist_sq > 1e-5 && dist_sq < min_d * min_d {
                let dist = dist_sq.sqrt();
                let push = (min_d - dist) * 0.5;
                let nx = d.x / dist;
                let nz = d.z / dist;
                bots[i].pos.x -= nx * push;
                bots[i].pos.z -= nz * push;
                bots[j].pos.x += nx * push;
                bots[j].pos.z += nz * push;
            }
        }
    }
}
