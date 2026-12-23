//! Core MW3rust tactical FPS game state, physics, combat loop, HUD layout,
//! particles, tracers, hitmarkers, killfeed, and unified touch/desktop input.

use crate::ai::{separate_bots, update_bot, Bot, BOT_HEIGHT};
use crate::audio::SoundEvent;
use crate::ballistics::{
    apply_spread, blast_falloff_damage, step_projectile, Loadout, Projectile, ProjectileKind,
    StepEvent, TargetHitbox, WeaponKind,
};
use crate::map::{Map, Material};
use crate::math::{clamp, lerp, yaw_pitch_forward, yaw_right, Aabb, Rng, Vec2, Vec3};

pub const PLAYER_RADIUS: f32 = 0.42;
pub const PLAYER_STAND_H: f32 = 1.78;
pub const PLAYER_CROUCH_H: f32 = 1.18;
pub const PLAYER_STAND_EYE: f32 = 1.60;
pub const PLAYER_CROUCH_EYE: f32 = 1.00;
pub const BASE_FOV_DEG: f32 = 72.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    Playing,
    Paused,
    GameOver,
    Credits,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }

    #[inline]
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
}

/// Unified touch + desktop input state fed every frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputState {
    /// Movement axis: x = strafe (-1..1), y = forward (-1..1).
    pub move_axis: Vec2,
    /// Camera rotation delta in radians (yaw, pitch) since last tick.
    pub look_delta: Vec2,
    pub fire: bool,
    pub ads: bool,
    pub jump_pressed: bool,
    pub crouch_toggle: bool,
    pub reload_pressed: bool,
    pub switch_pressed: bool,
    pub frag_pressed: bool,
    pub pause_pressed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Tracer {
    pub start: Vec3,
    pub end: Vec3,
    pub life: f32,
    pub max_life: f32,
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub size: f32,
    pub color: [f32; 4],
    pub life: f32,
    pub max_life: f32,
    pub gravity: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FlashLight {
    pub pos: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub life: f32,
    pub max_life: f32,
}

#[derive(Clone, Debug)]
pub struct KillfeedEntry {
    pub text: String,
    pub life: f32,
    pub is_breach: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct HudLayout {
    pub w: f32,
    pub h: f32,
    pub unit: f32,
    // In-game controls
    pub joy_center: Vec2,
    pub joy_radius: f32,
    pub btn_fire: Rect,
    pub btn_ads: Rect,
    pub btn_reload: Rect,
    pub btn_jump: Rect,
    pub btn_crouch: Rect,
    pub btn_switch: Rect,
    pub btn_frag: Rect,
    pub btn_pause: Rect,
    pub btn_restart: Rect,
    // Menu buttons
    pub menu_play: Rect,
    pub menu_credits: Rect,
    pub pause_resume: Rect,
    pub pause_restart: Rect,
    pub pause_menu: Rect,
    pub over_retry: Rect,
    pub over_menu: Rect,
    pub credits_back: Rect,
}

impl HudLayout {
    /// Compute ergonomic touch-friendly layout for both phones and tablets.
    pub fn compute(w: f32, h: f32) -> Self {
        let u = (w.min(h) / 10.0).clamp(42.0, 96.0);
        let pad = u * 0.34;
        let joy_r = u * 1.48;
        let joy_center = Vec2::new(pad + joy_r * 1.05, h - pad - joy_r * 1.02);

        // Right-side ergonomic combat cluster
        let fire_s = u * 1.62;
        let fire_x = w - pad - fire_s * 1.02;
        let fire_y = h - pad - fire_s * 1.32;
        let btn_fire = Rect::new(fire_x, fire_y, fire_s, fire_s);

        let sm = u * 0.98;
        let gap = u * 0.22;
        let btn_ads = Rect::new(fire_x - sm - gap * 1.1, fire_y + u * 0.14, sm * 1.05, sm * 1.05);
        let btn_jump = Rect::new(fire_x + (fire_s - sm) * 0.35, fire_y - sm - gap, sm, sm);
        let btn_crouch = Rect::new(fire_x - sm - gap * 1.1, fire_y + sm * 1.05 + gap * 1.2, sm * 1.05, sm * 0.82);
        let btn_reload = Rect::new(btn_ads.x - sm - gap, fire_y + u * 0.28, sm, sm * 0.88);
        let btn_switch = Rect::new(btn_ads.x, btn_jump.y - u * 0.05, sm * 1.05, sm * 0.84);
        let btn_frag = Rect::new(btn_reload.x, btn_jump.y - u * 0.05, sm, sm * 0.84);

        // Top utility buttons
        let top_s = u * 0.78;
        let btn_pause = Rect::new(w - pad - top_s, pad * 0.75, top_s, top_s);
        let btn_restart = Rect::new(btn_pause.x - top_s - gap * 0.8, pad * 0.75, top_s, top_s);

        // Menu buttons
        let bw = (w * 0.30).clamp(220.0, 380.0);
        let bh = u * 1.02;
        let cx = w * 0.5 - bw * 0.5;
        let menu_play = Rect::new(cx, h * 0.52, bw, bh);
        let menu_credits = Rect::new(cx, h * 0.52 + bh + gap * 1.2, bw, bh * 0.88);

        let pause_resume = Rect::new(cx, h * 0.42, bw, bh);
        let pause_restart = Rect::new(cx, h * 0.42 + bh + gap, bw, bh * 0.9);
        let pause_menu = Rect::new(cx, h * 0.42 + bh * 1.9 + gap * 2.0, bw, bh * 0.9);

        let over_retry = Rect::new(cx, h * 0.62, bw, bh);
        let over_menu = Rect::new(cx, h * 0.62 + bh + gap, bw, bh * 0.88);

        let credits_back = Rect::new(cx, h * 0.72, bw, bh * 0.92);

        Self {
            w,
            h,
            unit: u,
            joy_center,
            joy_radius: joy_r,
            btn_fire,
            btn_ads,
            btn_reload,
            btn_jump,
            btn_crouch,
            btn_switch,
            btn_frag,
            btn_pause,
            btn_restart,
            menu_play,
            menu_credits,
            pause_resume,
            pause_restart,
            pause_menu,
            over_retry,
            over_menu,
            credits_back,
        }
    }
}

pub struct Game {
    pub screen: Screen,
    pub map: Map,
    pub rng: Rng,
    pub time: f32,

    // Player state
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub crouching: bool,
    pub eye_h: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub regen_delay: f32,
    pub loadout: Loadout,
    pub ads_blend: f32,
    pub recoil_kick: f32,
    pub weapon_bob: f32,
    pub pump_anim: f32,
    pub frag_throw_cd: f32,
    pub footstep_timer: f32,
    pub player_muzzle_flash: f32,
    pub screen_shake: f32,
    pub damage_vignette: f32,
    pub move_spread: f32,

    // Touch visuals (populated by platform layer)
    pub joy_active: bool,
    pub joy_knob: Vec2,

    // Combat & waves
    pub wave: u32,
    pub wave_pending_spawns: usize,
    pub wave_spawn_timer: f32,
    pub wave_break_timer: f32,
    pub wave_banner_timer: f32,
    pub bots: Vec<Bot>,
    next_bot_id: usize,
    pub kills: u32,
    pub breaches: u32,
    pub score: u32,

    // Effects
    pub projectiles: Vec<Projectile>,
    pub tracers: Vec<Tracer>,
    pub particles: Vec<Particle>,
    pub flashes: Vec<FlashLight>,
    pub hitmarker_timer: f32,
    pub hitmarker_kill: bool,
    pub killfeed: Vec<KillfeedEntry>,
    pub pending_sounds: Vec<SoundEvent>,

    // Reusable scratch buffers
    events_scratch: Vec<StepEvent>,
    hitboxes_scratch: Vec<TargetHitbox>,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    pub fn new() -> Self {
        let map = Map::build_compound();
        let spawn = map.spawn_player;
        let yaw = map.spawn_player_yaw;
        Self {
            screen: Screen::Start,
            map,
            rng: Rng::new(0x004D_5733_2026_1224),
            time: 0.0,
            player_pos: spawn,
            player_vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            grounded: true,
            crouching: false,
            eye_h: PLAYER_STAND_EYE,
            hp: 100.0,
            max_hp: 100.0,
            regen_delay: 0.0,
            loadout: Loadout::new(),
            ads_blend: 0.0,
            recoil_kick: 0.0,
            weapon_bob: 0.0,
            pump_anim: 0.0,
            frag_throw_cd: 0.0,
            footstep_timer: 0.0,
            player_muzzle_flash: 0.0,
            screen_shake: 0.0,
            damage_vignette: 0.0,
            move_spread: 0.0,
            joy_active: false,
            joy_knob: Vec2::new(0.0, 0.0),
            wave: 1,
            wave_pending_spawns: 0,
            wave_spawn_timer: 0.0,
            wave_break_timer: 0.0,
            wave_banner_timer: 0.0,
            bots: Vec::with_capacity(16),
            next_bot_id: 1,
            kills: 0,
            breaches: 0,
            score: 0,
            projectiles: Vec::with_capacity(48),
            tracers: Vec::with_capacity(48),
            particles: Vec::with_capacity(256),
            flashes: Vec::with_capacity(8),
            hitmarker_timer: 0.0,
            hitmarker_kill: false,
            killfeed: Vec::with_capacity(6),
            pending_sounds: Vec::with_capacity(16),
            events_scratch: Vec::with_capacity(32),
            hitboxes_scratch: Vec::with_capacity(16),
        }
    }

    pub fn start_new_match(&mut self) {
        self.map.reset_destructibles();
        self.player_pos = self.map.spawn_player;
        self.player_vel = Vec3::ZERO;
        self.yaw = self.map.spawn_player_yaw;
        self.pitch = 0.0;
        self.grounded = true;
        self.crouching = false;
        self.eye_h = PLAYER_STAND_EYE;
        self.hp = self.max_hp;
        self.regen_delay = 0.0;
        self.loadout = Loadout::new();
        self.ads_blend = 0.0;
        self.recoil_kick = 0.0;
        self.pump_anim = 0.0;
        self.frag_throw_cd = 0.0;
        self.player_muzzle_flash = 0.0;
        self.screen_shake = 0.0;
        self.damage_vignette = 0.0;
        self.bots.clear();
        self.projectiles.clear();
        self.tracers.clear();
        self.particles.clear();
        self.flashes.clear();
        self.killfeed.clear();
        self.hitmarker_timer = 0.0;
        self.kills = 0;
        self.breaches = 0;
        self.score = 0;
        self.wave = 1;
        self.begin_wave(1);
        self.screen = Screen::Playing;
    }

    fn begin_wave(&mut self, wave: u32) {
        self.wave = wave;
        let total = (3 + wave as usize * 2).min(16);
        self.wave_pending_spawns = total;
        self.wave_spawn_timer = 0.25;
        self.wave_banner_timer = 2.6;
        self.wave_break_timer = 0.0;
        self.push_sound(SoundEvent::WaveStart);
        // Spawn first 2 immediately so combat begins briskly
        let initial = total.min(2);
        for _ in 0..initial {
            self.spawn_one_bot();
            self.wave_pending_spawns -= 1;
        }
    }

    fn spawn_one_bot(&mut self) {
        // Choose spawn farthest from player (with randomness) so bots never pop in front of camera
        let mut best_pos = self.map.bot_spawns[0];
        let mut best_score = f32::NEG_INFINITY;
        for &sp in &self.map.bot_spawns {
            let d = sp.xz_dist(self.player_pos);
            let sc = d.min(26.0) + self.rng.range(0.0, 9.0);
            if sc > best_score {
                best_score = sc;
                best_pos = sp;
            }
        }
        let id = self.next_bot_id;
        self.next_bot_id += 1;
        let bot = Bot::spawn(id, best_pos, self.wave, &mut self.rng);
        self.bots.push(bot);
    }

    #[inline]
    pub fn push_sound(&mut self, s: SoundEvent) {
        if self.pending_sounds.len() < 16 {
            self.pending_sounds.push(s);
        }
    }

    pub fn take_sounds(&mut self) -> Vec<SoundEvent> {
        std::mem::take(&mut self.pending_sounds)
    }

    pub fn player_eye(&self) -> Vec3 {
        self.player_pos + Vec3::new(0.0, self.eye_h, 0.0)
    }

    pub fn current_fov_deg(&self) -> f32 {
        let ads_fov = self.loadout.active.spec().ads_fov_deg;
        lerp(BASE_FOV_DEG, ads_fov, self.ads_blend)
    }

    pub fn alive_bots_count(&self) -> usize {
        self.bots.iter().filter(|b| b.alive).count() + self.wave_pending_spawns
    }

    pub fn camera_transform(&self) -> (Vec3, Vec3) {
        if matches!(self.screen, Screen::Start | Screen::Credits) {
            let ang = self.time * 0.22;
            let eye = Vec3::new(ang.sin() * 19.5, 9.2 + (self.time * 0.35).sin() * 0.8, ang.cos() * 16.5);
            let target = Vec3::new(0.0, 1.5, 0.0);
            return (eye, target);
        }

        let mut eye = self.player_eye();
        if self.screen_shake > 0.001 {
            let s = self.screen_shake;
            eye.x += (self.time * 91.0).sin() * s * 0.11;
            eye.y += (self.time * 117.0).cos() * s * 0.11;
        }
        let fwd = yaw_pitch_forward(self.yaw, clamp(self.pitch + self.recoil_kick * 0.45, -1.42, 1.42));
        (eye, eye + fwd)
    }

    pub fn step(&mut self, dt_raw: f32, input: &InputState) {
        let dt = clamp(dt_raw, 0.0, 0.05);
        self.time += dt;

        // Ambient particles continue even on Start/GameOver for living diorama
        if self.screen != Screen::Playing {
            self.update_effects(dt);
            return;
        }

        if input.pause_pressed {
            self.screen = Screen::Paused;
            self.push_sound(SoundEvent::UiClick);
            return;
        }

        // Camera look
        self.yaw += input.look_delta.x;
        self.pitch = clamp(self.pitch + input.look_delta.y, -1.35, 1.35);

        // Crouch toggle
        if input.crouch_toggle {
            self.crouching = !self.crouching;
        }
        let target_eye = if self.crouching { PLAYER_CROUCH_EYE } else { PLAYER_STAND_EYE };
        self.eye_h = lerp(self.eye_h, target_eye, (dt * 12.0).min(1.0));
        let player_h = if self.crouching { PLAYER_CROUCH_H } else { PLAYER_STAND_H };

        // Smooth movement with responsive acceleration
        let fwd = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = yaw_right(self.yaw);
        let wish = (fwd * input.move_axis.y + right * input.move_axis.x).normalize_or_zero();
        let move_mag = input.move_axis.len().min(1.0);
        let mut max_speed = if self.crouching { 3.3 } else { 5.9 };
        if input.ads {
            max_speed *= 0.62;
        }
        let target_vel = wish * (max_speed * move_mag);
        let accel = if self.grounded { 14.0 } else { 4.2 };
        let t = (accel * dt).min(1.0);
        self.player_vel.x = lerp(self.player_vel.x, target_vel.x, t);
        self.player_vel.z = lerp(self.player_vel.z, target_vel.z, t);

        if input.jump_pressed && self.grounded {
            self.player_vel.y = 6.2;
            self.grounded = false;
            self.crouching = false;
            self.push_sound(SoundEvent::Footstep(0.9));
        }

        self.player_vel.y -= 17.5 * dt;
        let next_pos = self.player_pos + self.player_vel * dt;
        let (resolved, grounded) = self.map.resolve_cylinder(next_pos, PLAYER_RADIUS, player_h);
        self.player_pos = resolved;
        self.grounded = grounded;
        if grounded && self.player_vel.y < 0.0 {
            self.player_vel.y = 0.0;
        }

        // Footsteps & weapon bob
        let horiz_speed = (self.player_vel.x * self.player_vel.x + self.player_vel.z * self.player_vel.z).sqrt();
        self.move_spread = clamp(horiz_speed / 6.0, 0.0, 1.0);
        if self.grounded && horiz_speed > 0.7 {
            self.weapon_bob += horiz_speed * dt * 1.9;
            self.footstep_timer -= dt * (horiz_speed / 4.5);
            if self.footstep_timer <= 0.0 {
                self.footstep_timer = if self.crouching { 0.56 } else { 0.42 };
                self.push_sound(SoundEvent::Footstep(if self.crouching { 0.35 } else { 0.65 }));
            }
        } else {
            self.footstep_timer = 0.1;
        }

        // ADS transition (don't ADS while reloading)
        let ads_target = if input.ads && !self.loadout.is_reloading() { 1.0 } else { 0.0 };
        self.ads_blend = lerp(self.ads_blend, ads_target, (dt * 14.0).min(1.0));

        // Weapon timers & switching
        if input.switch_pressed {
            self.loadout.switch_next();
            self.push_sound(SoundEvent::ReloadClick);
        }
        if input.reload_pressed {
            if self.loadout.start_reload() {
                self.push_sound(SoundEvent::ReloadClick);
            }
        }
        let reloaded = self.loadout.tick(dt);
        if reloaded {
            self.push_sound(SoundEvent::ReloadClick);
        }
        self.recoil_kick = lerp(self.recoil_kick, 0.0, (dt * 13.0).min(1.0));
        self.pump_anim = (self.pump_anim - dt * 2.8).max(0.0);
        self.frag_throw_cd = (self.frag_throw_cd - dt).max(0.0);
        self.player_muzzle_flash = (self.player_muzzle_flash - dt).max(0.0);
        self.screen_shake = (self.screen_shake - dt * 3.8).max(0.0);
        self.damage_vignette = (self.damage_vignette - dt * 1.75).max(0.0);
        self.hitmarker_timer = (self.hitmarker_timer - dt).max(0.0);
        self.wave_banner_timer = (self.wave_banner_timer - dt).max(0.0);

        // Gentle health regeneration (classic MW3 feel)
        if self.regen_delay > 0.0 {
            self.regen_delay -= dt;
        } else if self.hp > 0.0 && self.hp < self.max_hp {
            self.hp = (self.hp + 14.0 * dt).min(self.max_hp);
        }

        // Throw frag grenade
        if input.frag_pressed && self.frag_throw_cd <= 0.0 && self.loadout.frags > 0 {
            self.throw_frag();
        }

        // Firing
        let spec = self.loadout.active.spec();
        if !input.fire {
            self.loadout.trigger_latched = false;
        }
        let want_fire = input.fire && (spec.automatic || !self.loadout.trigger_latched);
        if want_fire && self.loadout.fire_cd <= 0.0 && !self.loadout.is_reloading() {
            if self.loadout.current().mag > 0 {
                self.fire_player_weapon();
                self.loadout.trigger_latched = true;
            } else if self.loadout.start_reload() {
                self.push_sound(SoundEvent::ReloadClick);
            }
        }

        // Wave spawning
        if self.wave_pending_spawns > 0 {
            let alive_now = self.bots.iter().filter(|b| b.alive).count();
            if alive_now < 8 {
                self.wave_spawn_timer -= dt;
                if self.wave_spawn_timer <= 0.0 {
                    self.spawn_one_bot();
                    self.wave_pending_spawns -= 1;
                    self.wave_spawn_timer = 1.65;
                }
            }
        } else if self.bots.iter().all(|b| !b.alive) {
            if self.wave_break_timer <= 0.0 {
                self.wave_break_timer = 2.8;
                self.hp = (self.hp + 40.0).min(self.max_hp);
                self.loadout.resupply_wave();
                self.push_killfeed(format!("WAVE {} CLEARED +RESUPPLY", self.wave), true);
            } else {
                self.wave_break_timer -= dt;
                if self.wave_break_timer <= 0.0 {
                    let next = self.wave + 1;
                    self.begin_wave(next);
                }
            }
        }

        // Update AI bots
        let p_eye = self.player_eye();
        let p_pos = self.player_pos;
        let mut enemy_shots = Vec::new();
        for b in &mut self.bots {
            if let Some(shot) = update_bot(b, dt, p_eye, p_pos, self.wave, &self.map, &mut self.rng) {
                enemy_shots.push((shot, b.pos));
            }
        }
        separate_bots(&mut self.bots);

        for (shot, bpos) in enemy_shots {
            let dist = bpos.xz_dist(self.player_pos);
            let vol = (1.0 - dist / 34.0).clamp(0.10, 1.0);
            self.push_sound(SoundEvent::EnemyShot(vol));
            self.flashes.push(FlashLight {
                pos: shot.origin,
                color: [1.0, 0.72, 0.25],
                intensity: 3.5,
                life: 0.07,
                max_life: 0.07,
            });
            self.projectiles.push(Projectile {
                kind: ProjectileKind::Bullet,
                from_player: false,
                weapon: WeaponKind::Rifle,
                pos: shot.origin,
                prev_pos: shot.origin,
                vel: shot.dir * 66.0,
                damage: shot.damage,
                knockback: 0.0,
                gravity_scale: 0.55,
                life: 1.2,
                penetrations_left: 1,
                last_hit_block: usize::MAX,
                blast_radius: 0.0,
            });
        }

        // Step projectiles (player + enemy bullets, rockets, frags)
        self.step_all_projectiles(dt);

        // Update tracers, debris particles, dynamic flash lights, killfeed
        self.update_effects(dt);

        // Clean dead bots periodically once vector grows
        if self.bots.len() > 24 {
            self.bots.retain(|b| b.alive);
        }
    }

    fn fire_player_weapon(&mut self) {
        let kind = self.loadout.active;
        let spec = kind.spec();
        self.loadout.current_mut().mag -= 1;
        self.loadout.fire_cd = spec.fire_interval;
        self.recoil_kick = (self.recoil_kick + spec.recoil_pitch * 3.0).min(0.45);
        self.pitch = clamp(self.pitch + spec.recoil_pitch * (1.0 - self.ads_blend * 0.45), -1.35, 1.35);
        self.yaw += self.rng.range(-spec.recoil_yaw, spec.recoil_yaw) * (1.0 - self.ads_blend * 0.4);
        self.player_muzzle_flash = 0.065;
        self.screen_shake = (self.screen_shake + match kind {
            WeaponKind::Rifle => 0.14,
            WeaponKind::Shotgun => 0.48,
            WeaponKind::Rpg => 0.72,
        }).min(1.0);

        let eye = self.player_eye();
        let fwd = yaw_pitch_forward(self.yaw, self.pitch);
        let right = yaw_right(self.yaw);
        let muzzle_pos = eye + fwd * 0.55 + right * lerp(0.18, 0.02, self.ads_blend) - Vec3::UP * 0.08;

        match kind {
            WeaponKind::Rifle => {
                self.push_sound(SoundEvent::RifleShot);
                let spread = lerp(spec.spread_hip, spec.spread_ads, self.ads_blend) + self.move_spread * 0.015 * (1.0 - self.ads_blend);
                let dir = apply_spread(fwd, spread, &mut self.rng);
                self.projectiles.push(Projectile {
                    kind: ProjectileKind::Bullet,
                    from_player: true,
                    weapon: kind,
                    pos: eye,
                    prev_pos: muzzle_pos,
                    vel: dir * spec.muzzle_speed,
                    damage: spec.damage,
                    knockback: spec.knockback,
                    gravity_scale: spec.gravity_scale,
                    life: 1.4,
                    penetrations_left: spec.max_penetrations,
                    last_hit_block: usize::MAX,
                    blast_radius: 0.0,
                });
                self.flashes.push(FlashLight {
                    pos: muzzle_pos,
                    color: [1.0, 0.80, 0.36],
                    intensity: 4.5,
                    life: 0.06,
                    max_life: 0.06,
                });
            }
            WeaponKind::Shotgun => {
                self.push_sound(SoundEvent::ShotgunShot);
                self.pump_anim = 1.0;
                let spread = lerp(spec.spread_hip, spec.spread_ads, self.ads_blend);
                for _ in 0..spec.pellets {
                    let dir = apply_spread(fwd, spread, &mut self.rng);
                    self.projectiles.push(Projectile {
                        kind: ProjectileKind::Bullet,
                        from_player: true,
                        weapon: kind,
                        pos: eye,
                        prev_pos: muzzle_pos,
                        vel: dir * spec.muzzle_speed,
                        damage: spec.damage,
                        knockback: spec.knockback,
                        gravity_scale: spec.gravity_scale,
                        life: 0.8,
                        penetrations_left: spec.max_penetrations,
                        last_hit_block: usize::MAX,
                        blast_radius: 0.0,
                    });
                }
                self.flashes.push(FlashLight {
                    pos: muzzle_pos,
                    color: [1.0, 0.70, 0.25],
                    intensity: 6.5,
                    life: 0.09,
                    max_life: 0.09,
                });
            }
            WeaponKind::Rpg => {
                self.push_sound(SoundEvent::RpgLaunch);
                let dir = apply_spread(fwd, lerp(spec.spread_hip, spec.spread_ads, self.ads_blend), &mut self.rng);
                self.projectiles.push(Projectile {
                    kind: ProjectileKind::Rocket,
                    from_player: true,
                    weapon: kind,
                    pos: eye + fwd * 0.65,
                    prev_pos: eye + fwd * 0.4,
                    vel: dir * spec.muzzle_speed,
                    damage: spec.damage,
                    knockback: spec.knockback,
                    gravity_scale: spec.gravity_scale,
                    life: 3.5,
                    penetrations_left: 0,
                    last_hit_block: usize::MAX,
                    blast_radius: 5.8,
                });
                self.flashes.push(FlashLight {
                    pos: muzzle_pos,
                    color: [1.0, 0.56, 0.16],
                    intensity: 8.5,
                    life: 0.16,
                    max_life: 0.16,
                });
                self.spawn_smoke_burst(muzzle_pos - fwd * 0.2, 6);
            }
        }
    }

    pub fn throw_frag(&mut self) {
        self.loadout.frags -= 1;
        self.frag_throw_cd = 0.85;
        self.push_sound(SoundEvent::GrenadePin);
        let eye = self.player_eye();
        let fwd = yaw_pitch_forward(self.yaw, self.pitch);
        let launch_dir = (fwd + Vec3::new(0.0, 0.24, 0.0)).normalize_or_zero();
        let start = eye + fwd * 0.55;
        self.projectiles.push(Projectile {
            kind: ProjectileKind::Frag,
            from_player: true,
            weapon: WeaponKind::Rpg,
            pos: start,
            prev_pos: start,
            vel: launch_dir * 16.5 + self.player_vel * 0.3,
            damage: 135.0,
            knockback: 14.0,
            gravity_scale: 1.15,
            life: 1.75,
            penetrations_left: 0,
            last_hit_block: usize::MAX,
            blast_radius: 5.2,
        });
    }

    fn step_all_projectiles(&mut self, dt: f32) {
        self.hitboxes_scratch.clear();
        for b in &self.bots {
            if b.alive {
                self.hitboxes_scratch.push(b.hitbox());
            }
        }
        // Player hitbox appended with sentinel id = 0 for enemy shots
        let p_h = if self.crouching { PLAYER_CROUCH_H } else { PLAYER_STAND_H };
        let player_hb = TargetHitbox {
            id: 0,
            body: Aabb::new(
                self.player_pos + Vec3::new(-PLAYER_RADIUS, 0.0, -PLAYER_RADIUS),
                self.player_pos + Vec3::new(PLAYER_RADIUS, p_h - 0.25, PLAYER_RADIUS),
            ),
            head: Aabb::new(
                self.player_pos + Vec3::new(-0.22, p_h - 0.25, -0.22),
                self.player_pos + Vec3::new(0.22, p_h, 0.22),
            ),
        };

        let mut i = 0;
        while i < self.projectiles.len() {
            let from_player = self.projectiles[i].from_player;
            let pkind = self.projectiles[i].kind;
            let prev = self.projectiles[i].pos;

            let targets: &[TargetHitbox] = if from_player {
                &self.hitboxes_scratch
            } else {
                std::slice::from_ref(&player_hb)
            };

            self.events_scratch.clear();
            let keep = step_projectile(
                &mut self.projectiles[i],
                dt,
                &mut self.map,
                targets,
                &mut self.events_scratch,
            );
            let now = self.projectiles[i].pos;

            // Add visible tracer for bullets and smoke trail for rockets
            if pkind == ProjectileKind::Bullet {
                let col = if from_player { [1.0, 0.90, 0.56] } else { [1.0, 0.44, 0.24] };
                self.tracers.push(Tracer {
                    start: prev,
                    end: now,
                    life: if from_player { 0.055 } else { 0.09 },
                    max_life: if from_player { 0.055 } else { 0.09 },
                    color: col,
                });
            } else if pkind == ProjectileKind::Rocket && keep {
                self.particles.push(Particle {
                    pos: now,
                    vel: Vec3::new(self.rng.range(-0.6, 0.6), self.rng.range(0.2, 1.0), self.rng.range(-0.6, 0.6)),
                    size: 0.22,
                    color: [0.85, 0.80, 0.72, 0.75],
                    life: 0.42,
                    max_life: 0.42,
                    gravity: -0.6,
                });
            }

            let evs = std::mem::take(&mut self.events_scratch);
            for ev in evs {
                self.handle_step_event(ev);
            }

            if keep {
                i += 1;
            } else {
                self.projectiles.swap_remove(i);
            }
        }
    }

    fn handle_step_event(&mut self, ev: StepEvent) {
        match ev {
            StepEvent::Impact { pos, normal, mat, penetrated } => {
                let count = if penetrated { 5 } else { 6 };
                let color = match mat {
                    Material::Wood | Material::Door | Material::BreachPanel => [0.68, 0.46, 0.24, 1.0],
                    Material::Metal => [1.0, 0.82, 0.34, 1.0],
                    _ => [0.78, 0.74, 0.66, 0.95],
                };
                for _ in 0..count {
                    let spread = Vec3::new(
                        self.rng.range(-1.0, 1.0),
                        self.rng.range(-0.2, 1.0),
                        self.rng.range(-1.0, 1.0),
                    );
                    self.particles.push(Particle {
                        pos: pos + normal * 0.04,
                        vel: (normal * 2.6 + spread * 2.4),
                        size: if matches!(mat, Material::Wood | Material::Door) { 0.085 } else { 0.065 },
                        color,
                        life: self.rng.range(0.18, 0.38),
                        max_life: 0.38,
                        gravity: 11.0,
                    });
                }
            }
            StepEvent::TargetHit { target_id, pos, damage, headshot, knockback, from_player, weapon } => {
                if from_player {
                    self.hitmarker_timer = 0.20;
                    if let Some(b) = self.bots.iter_mut().find(|b| b.id == target_id && b.alive) {
                        b.hp -= damage;
                        b.hit_flash = 0.14;
                        b.vel += knockback;
                        if b.hp <= 0.0 {
                            b.alive = false;
                            let cs = b.callsign;
                            self.hitmarker_kill = true;
                            self.kills += 1;
                            self.score += if headshot { 150 } else { 100 };
                            self.push_sound(SoundEvent::KillConfirm);
                            let hs = if headshot { " HS" } else { "" };
                            self.push_killfeed(format!("YOU [{}]{} {}", weapon.short_tag(), hs, cs), false);
                            self.spawn_hit_burst(pos, 14, [0.72, 0.16, 0.14, 1.0]);
                        } else {
                            self.hitmarker_kill = false;
                            self.push_sound(SoundEvent::Hitmarker);
                            self.spawn_hit_burst(pos, 5, [0.85, 0.28, 0.22, 1.0]);
                        }
                    }
                } else if target_id == 0 {
                    self.damage_player(damage);
                }
            }
            StepEvent::BlockDestroyed { pos, mat } => {
                self.breaches += 1;
                self.score += 50;
                self.push_sound(SoundEvent::WoodBreak);
                let label = if mat == Material::Door { "DOOR DESTROYED" } else { "WALL BREACHED" };
                self.push_killfeed(format!("YOU {}", label), true);
                self.spawn_debris_burst(pos, Vec3::new(1.8, 2.0, 0.4), mat, 22);
            }
            StepEvent::FragBounce { .. } => {
                self.push_sound(SoundEvent::GrenadeBounce);
            }
            StepEvent::Explosion { pos, radius, damage, from_player, source_tag, destroyed_blocks } => {
                self.push_sound(SoundEvent::Explosion);
                self.screen_shake = (self.screen_shake + (1.0 - pos.xz_dist(self.player_pos) / 18.0).clamp(0.18, 1.0)).min(1.2);
                self.flashes.push(FlashLight {
                    pos: pos + Vec3::new(0.0, 0.5, 0.0),
                    color: [1.0, 0.62, 0.18],
                    intensity: 14.0,
                    life: 0.28,
                    max_life: 0.28,
                });

                // Fireball & smoke particles
                for i in 0..28 {
                    let v = Vec3::new(
                        self.rng.range(-1.0, 1.0),
                        self.rng.range(0.15, 1.3),
                        self.rng.range(-1.0, 1.0),
                    ).normalize_or_zero() * self.rng.range(2.5, 10.5);
                    let fire = i < 16;
                    self.particles.push(Particle {
                        pos: pos + Vec3::new(self.rng.range(-0.3, 0.3), self.rng.range(0.0, 0.4), self.rng.range(-0.3, 0.3)),
                        vel: v,
                        size: if fire { self.rng.range(0.24, 0.52) } else { self.rng.range(0.32, 0.65) },
                        color: if fire { [1.0, 0.55 + self.rng.range(0.0, 0.3), 0.12, 0.95] } else { [0.28, 0.26, 0.24, 0.80] },
                        life: if fire { self.rng.range(0.22, 0.45) } else { self.rng.range(0.55, 0.95) },
                        max_life: if fire { 0.45 } else { 0.95 },
                        gravity: if fire { -1.5 } else { -1.2 },
                    });
                }

                // Debris from destroyed doors & breachable walls
                for (c, sz, mat) in destroyed_blocks {
                    self.breaches += 1;
                    self.score += 75;
                    self.push_sound(SoundEvent::WoodBreak);
                    let tag = if mat == Material::Door { "DOOR" } else { "BREACH" };
                    self.push_killfeed(format!("YOU [{}] {}", source_tag, tag), true);
                    self.spawn_debris_burst(c, sz, mat, 26);
                }

                // Blast damage + knockback to bots
                let mut any_hit = false;
                let mut any_kill = false;
                for b in &mut self.bots {
                    if !b.alive {
                        continue;
                    }
                    let center = b.pos + Vec3::new(0.0, BOT_HEIGHT * 0.5, 0.0);
                    let d = blast_falloff_damage(pos, center, radius, damage);
                    if d > 1.0 {
                        any_hit = true;
                        b.hp -= d;
                        b.hit_flash = 0.22;
                        let away = (center - pos).normalize_or_zero();
                        b.vel += away * 10.5 + Vec3::new(0.0, 4.5, 0.0);
                        if b.hp <= 0.0 {
                            b.alive = false;
                            any_kill = true;
                            self.kills += 1;
                            self.score += 125;
                            let cs = b.callsign;
                            self.killfeed.push(KillfeedEntry {
                                text: format!("YOU [{}] {}", source_tag, cs),
                                life: 4.5,
                                is_breach: false,
                            });
                        }
                    }
                }
                if self.killfeed.len() > 5 {
                    let drop = self.killfeed.len() - 5;
                    self.killfeed.drain(0..drop);
                }
                if from_player && any_hit {
                    self.hitmarker_timer = 0.26;
                    self.hitmarker_kill = any_kill;
                    self.push_sound(if any_kill { SoundEvent::KillConfirm } else { SoundEvent::Hitmarker });
                }

                // Self blast damage (scaled gently so rocket jumps / close breaches stay fun)
                let pd = blast_falloff_damage(pos, self.player_eye(), radius * 0.9, damage * 0.42);
                if pd > 2.0 {
                    self.damage_player(pd);
                    let away = (self.player_pos - pos).horizontal_xz().normalize_or_zero();
                    self.player_vel += away * 5.0;
                }
            }
        }
    }

    pub fn damage_player(&mut self, amount: f32) {
        if self.screen != Screen::Playing || self.hp <= 0.0 {
            return;
        }
        self.hp = (self.hp - amount).max(0.0);
        self.regen_delay = 3.2;
        self.damage_vignette = (self.damage_vignette + 0.58).min(1.0);
        self.screen_shake = (self.screen_shake + 0.22).min(0.95);
        self.push_sound(SoundEvent::PlayerHurt);
        if self.hp <= 0.0 {
            self.screen = Screen::GameOver;
        }
    }

    fn spawn_hit_burst(&mut self, pos: Vec3, count: usize, color: [f32; 4]) {
        for _ in 0..count {
            self.particles.push(Particle {
                pos,
                vel: Vec3::new(self.rng.range(-3.2, 3.2), self.rng.range(0.5, 3.5), self.rng.range(-3.2, 3.2)),
                size: self.rng.range(0.06, 0.12),
                color,
                life: self.rng.range(0.18, 0.36),
                max_life: 0.36,
                gravity: 11.5,
            });
        }
    }

    fn spawn_smoke_burst(&mut self, pos: Vec3, count: usize) {
        for _ in 0..count {
            self.particles.push(Particle {
                pos,
                vel: Vec3::new(self.rng.range(-1.8, 1.8), self.rng.range(0.4, 2.0), self.rng.range(-1.8, 1.8)),
                size: self.rng.range(0.18, 0.36),
                color: [0.80, 0.78, 0.74, 0.72],
                life: self.rng.range(0.35, 0.65),
                max_life: 0.65,
                gravity: -0.9,
            });
        }
    }

    fn spawn_debris_burst(&mut self, center: Vec3, size: Vec3, mat: Material, count: usize) {
        for i in 0..count {
            let offset = Vec3::new(
                self.rng.range(-size.x * 0.45, size.x * 0.45),
                self.rng.range(-size.y * 0.45, size.y * 0.45),
                self.rng.range(-size.z * 0.45, size.z * 0.45),
            );
            let is_amber = mat == Material::BreachPanel && i % 4 == 0;
            let color = if is_amber {
                [0.90, 0.56, 0.16, 1.0]
            } else {
                [0.58 + self.rng.range(-0.1, 0.1), 0.39 + self.rng.range(-0.08, 0.08), 0.21, 1.0]
            };
            self.particles.push(Particle {
                pos: center + offset,
                vel: Vec3::new(self.rng.range(-6.5, 6.5), self.rng.range(1.5, 6.8), self.rng.range(-6.5, 6.5)),
                size: self.rng.range(0.14, 0.28),
                color,
                life: self.rng.range(0.65, 1.45),
                max_life: 1.45,
                gravity: 14.0,
            });
        }
    }

    fn push_killfeed(&mut self, text: String, is_breach: bool) {
        self.killfeed.push(KillfeedEntry { text, life: 4.5, is_breach });
        if self.killfeed.len() > 5 {
            self.killfeed.remove(0);
        }
    }

    fn update_effects(&mut self, dt: f32) {
        for tr in &mut self.tracers {
            tr.life -= dt;
        }
        self.tracers.retain(|t| t.life > 0.0);

        for p in &mut self.particles {
            p.life -= dt;
            p.vel.y -= p.gravity * dt;
            p.pos += p.vel * dt;
            if p.pos.y < 0.05 {
                p.pos.y = 0.05;
                p.vel.y *= -0.25;
                p.vel.x *= 0.65;
                p.vel.z *= 0.65;
            }
        }
        self.particles.retain(|p| p.life > 0.0);
        if self.particles.len() > 280 {
            let excess = self.particles.len() - 280;
            self.particles.drain(0..excess);
        }

        for fl in &mut self.flashes {
            fl.life -= dt;
        }
        self.flashes.retain(|f| f.life > 0.0);

        for kf in &mut self.killfeed {
            kf.life -= dt;
        }
        self.killfeed.retain(|k| k.life > 0.0);
    }
}
