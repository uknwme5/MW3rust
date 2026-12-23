//! Tactical enemy AI bots: patrol, cover-seeking, flanking, aiming, shooting,
//! muzzle flashes, knockback reactions, and wave management.

use crate::ballistics::TargetHitbox;
use crate::map::Map;
use crate::math::{clamp, wrap_angle, Aabb, Rng, Vec3};

pub const BOT_RADIUS: f32 = 0.38;
pub const BOT_HEIGHT: f32 = 1.78;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotState {
    Patrol,
    SeekCover,
    Flank,
    Engage,
    Reload,
}

#[derive(Clone, Debug)]
pub struct Bot {
    pub id: usize,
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
    pub walk_phase: f32,
    pub reaction_timer: f32,
    pub burst_left: i32,
    pub flank_sign: f32,
    pub last_seen_player: Vec3,
}

const CALLSIGNS: [&str; 12] = [
    "SPETZ-1", "GHOST-2", "VIPER-3", "ROOK-4", "JACKAL-5", "WOLF-6", "RAVEN-7", "COBRA-8",
    "NOMAD-9", "SABER-10", "KILO-11", "HAWK-12",
];

impl Bot {
    pub fn spawn(id: usize, pos: Vec3, wave: u32, rng: &mut Rng) -> Self {
        let max_hp = 82.0 + ((wave.saturating_sub(1) as f32) * 10.0).min(60.0);
        Self {
            id,
            callsign: CALLSIGNS[id % CALLSIGNS.len()],
            pos,
            vel: Vec3::ZERO,
            yaw: rng.range(-std::f32::consts::PI, std::f32::consts::PI),
            pitch: 0.0,
            hp: max_hp,
            max_hp,
            alive: true,
            state: BotState::Patrol,
            state_timer: rng.range(1.2, 3.0),
            target_pos: pos,
            fire_cd: rng.range(0.5, 1.2),
            ammo: 18,
            muzzle_flash: 0.0,
            hit_flash: 0.0,
            walk_phase: rng.range(0.0, 6.28),
            reaction_timer: 0.35,
            burst_left: 0,
            flank_sign: if rng.next_f32() < 0.5 { -1.0 } else { 1.0 },
            last_seen_player: pos,
        }
    }

    pub fn eye_pos(&self) -> Vec3 {
        self.pos + Vec3::new(0.0, 1.54, 0.0)
    }

    pub fn hitbox(&self) -> TargetHitbox {
        let body = Aabb::new(
            self.pos + Vec3::new(-0.34, 0.0, -0.34),
            self.pos + Vec3::new(0.34, 1.38, 0.34),
        );
        let head = Aabb::new(
            self.pos + Vec3::new(-0.20, 1.38, -0.20),
            self.pos + Vec3::new(0.20, 1.78, 0.20),
        );
        TargetHitbox {
            id: self.id,
            body,
            head,
        }
    }
}

/// Output command when a bot fires its rifle.
#[derive(Clone, Copy, Debug)]
pub struct BotShot {
    pub origin: Vec3,
    pub dir: Vec3,
    pub damage: f32,
}

/// Tick one bot's tactical FSM, movement, collision, and aiming.
pub fn update_bot(
    bot: &mut Bot,
    dt: f32,
    player_eye: Vec3,
    player_pos: Vec3,
    wave: u32,
    map: &Map,
    rng: &mut Rng,
) -> Option<BotShot> {
    if !bot.alive {
        return None;
    }

    bot.muzzle_flash = (bot.muzzle_flash - dt).max(0.0);
    bot.hit_flash = (bot.hit_flash - dt).max(0.0);
    bot.fire_cd = (bot.fire_cd - dt).max(0.0);
    bot.state_timer -= dt;

    let eye = bot.eye_pos();
    let to_player = player_eye - eye;
    let dist = to_player.len();
    let has_los = dist < 34.0 && map.has_line_of_sight(eye, player_eye);

    if has_los {
        bot.last_seen_player = player_pos;
    }

    // State transitions
    if bot.state == BotState::Reload {
        if bot.state_timer <= 0.0 {
            bot.ammo = 18;
            bot.state = if has_los { BotState::Engage } else { BotState::Flank };
            bot.state_timer = rng.range(1.6, 3.0);
        }
    } else if bot.ammo <= 0 {
        bot.state = BotState::Reload;
        bot.state_timer = 1.65;
        bot.target_pos = pick_cover_point(bot.pos, player_pos, map, rng);
    } else if bot.hp < bot.max_hp * 0.36 && has_los && bot.state != BotState::SeekCover && rng.next_f32() < 0.04 {
        bot.state = BotState::SeekCover;
        bot.state_timer = rng.range(2.2, 3.6);
        bot.target_pos = pick_cover_point(bot.pos, player_pos, map, rng);
    } else if has_los {
        if bot.state == BotState::Patrol {
            bot.state = if rng.next_f32() < 0.35 { BotState::Flank } else { BotState::Engage };
            bot.state_timer = rng.range(2.0, 3.5);
            bot.reaction_timer = (0.42 - (wave as f32) * 0.03).max(0.18);
        } else if bot.state_timer <= 0.0 {
            let roll = rng.next_f32();
            if roll < 0.45 {
                bot.state = BotState::Engage;
                bot.state_timer = rng.range(1.8, 3.0);
            } else if roll < 0.78 {
                bot.state = BotState::Flank;
                bot.state_timer = rng.range(2.2, 3.8);
                bot.flank_sign = -bot.flank_sign;
                bot.target_pos = pick_flank_point(bot.pos, player_pos, bot.flank_sign, map);
            } else {
                bot.state = BotState::SeekCover;
                bot.state_timer = rng.range(2.0, 3.4);
                bot.target_pos = pick_cover_point(bot.pos, player_pos, map, rng);
            }
        }
    } else if bot.state == BotState::Engage && bot.state_timer <= 0.0 {
        bot.state = BotState::Flank;
        bot.state_timer = rng.range(2.5, 4.0);
        bot.target_pos = bot.last_seen_player;
    } else if bot.state_timer <= 0.0 {
        bot.state = BotState::Patrol;
        bot.state_timer = rng.range(2.4, 4.6);
        if dist < 18.0 && rng.next_f32() < 0.55 {
            bot.target_pos = pick_flank_point(bot.pos, player_pos, bot.flank_sign, map);
        } else {
            let idx = rng.usize(map.patrol_points.len());
            bot.target_pos = map.patrol_points[idx];
        }
    }

    // Desired movement speed & direction
    let base_speed = (2.8 + (wave as f32) * 0.16).min(4.2);
    let mut move_dir;
    let desired_speed;

    match bot.state {
        BotState::Patrol => {
            desired_speed = base_speed * 0.72;
            move_dir = (bot.target_pos - bot.pos).horizontal_xz();
            if move_dir.len() < 1.1 {
                let idx = rng.usize(map.patrol_points.len());
                bot.target_pos = map.patrol_points[idx];
            }
        }
        BotState::SeekCover => {
            desired_speed = base_speed * 1.12;
            move_dir = (bot.target_pos - bot.pos).horizontal_xz();
            if move_dir.len() < 0.8 {
                move_dir = Vec3::ZERO;
            }
        }
        BotState::Flank => {
            desired_speed = base_speed * 1.05;
            let to_t = (bot.target_pos - bot.pos).horizontal_xz();
            if to_t.len() < 1.2 {
                let pdir = (player_pos - bot.pos).horizontal_xz().normalize_or_zero();
                move_dir = Vec3::new(-pdir.z * bot.flank_sign, 0.0, pdir.x * bot.flank_sign);
            } else {
                move_dir = to_t;
            }
        }
        BotState::Engage => {
            // Tactical strafe while maintaining optimal engagement distance
            desired_speed = base_speed * 0.58;
            let to_p = (player_pos - bot.pos).horizontal_xz();
            let pdir = to_p.normalize_or_zero();
            let strafe = Vec3::new(-pdir.z * bot.flank_sign, 0.0, pdir.x * bot.flank_sign);
            let radial = if dist < 6.5 {
                pdir * -0.55
            } else if dist > 16.0 {
                pdir * 0.6
            } else {
                Vec3::ZERO
            };
            move_dir = strafe + radial;
        }
        BotState::Reload => {
            desired_speed = base_speed * 0.9;
            move_dir = (bot.target_pos - bot.pos).horizontal_xz();
            if move_dir.len() < 0.9 {
                move_dir = Vec3::ZERO;
            }
        }
    }

    let move_n = move_dir.normalize_or_zero();
    // Apply smooth horizontal steering + decay knockback impulse
    let steer = move_n * desired_speed;
    bot.vel.x = bot.vel.x * (1.0 - (dt * 7.5).min(1.0)) + steer.x * (dt * 7.5).min(1.0);
    bot.vel.z = bot.vel.z * (1.0 - (dt * 7.5).min(1.0)) + steer.z * (dt * 7.5).min(1.0);
    bot.vel.y -= 18.0 * dt;

    let before = bot.pos;
    let next_pos = bot.pos + bot.vel * dt;
    let (resolved, grounded) = map.resolve_cylinder(next_pos, BOT_RADIUS, BOT_HEIGHT);
    bot.pos = resolved;
    if grounded && bot.vel.y < 0.0 {
        bot.vel.y = 0.0;
    }

    // If stuck against a corner/wall, nudge to a fresh flank/patrol direction
    let moved_dist = before.xz_dist(bot.pos);
    if move_n.len_sq() > 0.1 && moved_dist < desired_speed * dt * 0.22 {
        bot.flank_sign = -bot.flank_sign;
        let idx = rng.usize(map.patrol_points.len());
        bot.target_pos = map.patrol_points[idx];
    }

    bot.walk_phase += moved_dist * 4.2;

    // Rotate yaw/pitch smoothly toward player (when visible) or travel direction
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

    let horiz = (aim_vec.x * aim_vec.x + aim_vec.z * aim_vec.z).sqrt().max(0.01);
    bot.pitch = clamp(aim_vec.y.atan2(horiz), -0.65, 0.65);

    // Shooting logic
    if has_los && bot.state != BotState::Reload && bot.ammo > 0 {
        bot.reaction_timer = (bot.reaction_timer - dt).max(0.0);
        if bot.reaction_timer <= 0.0 && bot.fire_cd <= 0.0 && dyaw.abs() < 0.48 {
            if bot.burst_left <= 0 {
                bot.burst_left = 2 + rng.usize(3) as i32;
            }
            bot.ammo -= 1;
            bot.burst_left -= 1;
            bot.muzzle_flash = 0.085;
            bot.fire_cd = if bot.burst_left > 0 {
                rng.range(0.14, 0.22)
            } else {
                rng.range(0.75, 1.35)
            };

            let spread = (0.068 - (wave as f32) * 0.004).max(0.028);
            let dir = crate::ballistics::apply_spread(to_player.normalize_or_zero(), spread, rng);
            let dmg = (7.5 + (wave as f32) * 0.9).min(15.0);
            return Some(BotShot {
                origin: eye + dir * 0.55,
                dir,
                damage: dmg,
            });
        }
    }

    None
}

fn pick_cover_point(bot_pos: Vec3, player_pos: Vec3, map: &Map, rng: &mut Rng) -> Vec3 {
    let mut best = map.cover_points[rng.usize(map.cover_points.len())];
    let mut best_score = f32::NEG_INFINITY;
    for &c in &map.cover_points {
        let d_bot = c.xz_dist(bot_pos);
        let d_player = c.xz_dist(player_pos);
        let hidden_bonus = if !map.has_line_of_sight(c + Vec3::new(0.0, 1.4, 0.0), player_pos + Vec3::new(0.0, 1.5, 0.0)) {
            8.0
        } else {
            0.0
        };
        let score = hidden_bonus + d_player.min(18.0) * 0.35 - d_bot * 0.45 + rng.range(0.0, 2.5);
        if score > best_score {
            best_score = score;
            best = c;
        }
    }
    best
}

fn pick_flank_point(bot_pos: Vec3, player_pos: Vec3, flank_sign: f32, map: &Map) -> Vec3 {
    let to_p = (player_pos - bot_pos).horizontal_xz().normalize_or_zero();
    let side = Vec3::new(-to_p.z * flank_sign, 0.0, to_p.x * flank_sign);
    let desired = player_pos + side * 9.5 - to_p * 3.0;
    let mut best = desired;
    let mut best_d = f32::INFINITY;
    for &p in &map.patrol_points {
        let d = p.xz_dist(desired);
        if d < best_d {
            best_d = d;
            best = p;
        }
    }
    best
}

/// Separate overlapping alive bots so they don't stack inside each other.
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
