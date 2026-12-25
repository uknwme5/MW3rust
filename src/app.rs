//! Core MW3rust v2.0.0 game simulation: OPERATION BROKEN IRON 4-zone campaign,
//! movement (walk/sprint/slide/lean/crouch/jump), arsenal, killstreak UAV,
//! decals, shell casings, settings/HUD/save persistence, and UI screens.

use std::path::PathBuf;

use crate::ai::{alert_squad, separate_bots, update_bot, Bot, BOT_HEIGHT};
use crate::audio::SoundEvent;
use crate::ballistics::{
    apply_spread, blast_falloff_damage, step_projectile, Loadout, Projectile, ProjectileKind,
    StepEvent, TargetHitbox, WeaponKind,
};
use crate::config::{GameSettings, HudConfig, HudElementId};
use crate::input::FrameInput;
use crate::map::{Map, Material};
use crate::math::{clamp, lerp, yaw_pitch_forward, yaw_right, Aabb, Rng, Vec2, Vec3};
use crate::mission::{MissionController, MissionEvent, MissionState};
use crate::save::{CampaignSave, CheckpointData};

pub const PLAYER_RADIUS: f32 = 0.42;
pub const PLAYER_STAND_H: f32 = 1.78;
pub const PLAYER_CROUCH_H: f32 = 1.18;
pub const PLAYER_STAND_EYE: f32 = 1.60;
pub const PLAYER_CROUCH_EYE: f32 = 0.98;
pub const BASE_FOV_DEG: f32 = 72.0;
pub const REGEN_DELAY_SECS: f32 = 4.0;
pub const UAV_STREAK_REQ: u32 = 3;
pub const UAV_DURATION_SECS: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    MissionSelect,
    Loadout,
    Settings,
    HudEditor,
    Credits,
    Playing,
    Paused,
    MissionComplete,
    GameOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Video = 0,
    Audio = 1,
    Sensitivity = 2,
    Controls = 3,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [Self::Video, Self::Audio, Self::Sensitivity, Self::Controls];
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "VIDEO",
            Self::Audio => "AUDIO",
            Self::Sensitivity => "SENS",
            Self::Controls => "CTRL",
        }
    }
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
pub struct Decal {
    pub pos: Vec3,
    pub normal: Vec3,
    pub size: f32,
    pub life: f32,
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
    pub accent: bool,
}

pub struct Game {
    pub screen: Screen,
    pub prev_screen: Screen, // so Settings / HudEditor return cleanly to Start or Paused
    pub settings_tab: SettingsTab,
    pub hud_editor_selected: HudElementId,
    pub exit_requested: bool,

    // Persistence
    pub storage_dir: Option<PathBuf>,
    pub settings: GameSettings,
    pub hud_cfg: HudConfig,
    pub save: CampaignSave,
    pub settings_dirty: bool,

    // World & Campaign
    pub map: Map,
    pub mission: MissionController,
    pub rng: Rng,
    pub time: f32,
    pub real_time: f32,

    // Player
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub was_grounded: bool,
    pub crouching: bool,
    pub eye_h: f32,
    pub slide_timer: f32,
    pub slide_cd: f32,
    pub slide_dir: Vec3,
    pub sprint_blend: f32,
    pub lean_blend: f32,
    pub lean_active: f32,
    pub land_punch: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub regen_delay: f32,
    pub heartbeat_timer: f32,
    pub damage_vignette: f32,
    pub damage_dir_angle: f32, // relative to player forward (radians)
    pub damage_dir_timer: f32,

    // Weapons
    pub loadout: Loadout,
    pub ads_blend: f32,
    pub recoil_kick: f32,
    pub weapon_bob: f32,
    pub pump_anim: f32,
    pub frag_throw_cd: f32,
    pub footstep_timer: f32,
    pub player_muzzle_flash: f32,
    pub screen_shake: f32,
    pub move_spread: f32,
    pub reload_mag_sound_played: bool,

    // Killstreak (UAV)
    pub killstreak: u32,
    pub uav_ready: bool,
    pub uav_timer: f32,
    pub uav_sweep_angle: f32,

    // Touch visuals
    pub joy_active: bool,
    pub joy_knob: Vec2,

    // Enemies & stats
    pub bots: Vec<Bot>,
    next_bot_id: usize,
    /// Bitmask of zones whose enemy squads have already been spawned this
    /// campaign session. Makes `spawn_zone_enemies` idempotent so a breach
    /// or mission-select re-entry never double-spawns a zone.
    spawned_zones: u8,
    pub score: u32,
    pub headshot_toast_timer: f32,

    /// Seconds of spawn protection remaining after loading a checkpoint.
    /// Enemies cannot damage the player while this is > 0.
    pub spawn_protection_timer: f32,

    // Effects
    pub projectiles: Vec<Projectile>,
    pub tracers: Vec<Tracer>,
    pub particles: Vec<Particle>,
    pub decals: Vec<Decal>,
    pub flashes: Vec<FlashLight>,
    pub hitmarker_timer: f32,
    pub hitmarker_kill: bool,
    pub killfeed: Vec<KillfeedEntry>,
    pub pending_sounds: Vec<SoundEvent>,

    // Runtime diagnostics
    pub measured_fps: f32,
    pub gyro_available: bool,
    pub gl_version_label: &'static str,
    #[cfg(feature = "dev_diagnostics")]
    pub diag_frame_ms: f32,
    #[cfg(feature = "dev_diagnostics")]
    pub diag_mem_kb: u64,

    // Scratch buffers
    events_scratch: Vec<StepEvent>,
    hitboxes_scratch: Vec<TargetHitbox>,
    mission_events_scratch: Vec<MissionEvent>,
    flare_smoke_timer: f32,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    pub fn new() -> Self {
        let map = Map::build_campaign();
        let mission = MissionController::new(
            map.breach_door_pos,
            map.courtyard_gate_pos,
            map.intel_pos,
            map.extraction_pos,
            map.north_exit_pos,
        );
        let spawn = map.spawn_player;
        let yaw = map.spawn_player_yaw;
        Self {
            screen: Screen::Start,
            prev_screen: Screen::Start,
            settings_tab: SettingsTab::Video,
            hud_editor_selected: HudElementId::Fire,
            exit_requested: false,
            storage_dir: None,
            settings: GameSettings::default(),
            hud_cfg: HudConfig::default(),
            save: CampaignSave::default(),
            settings_dirty: false,
            map,
            mission,
            rng: Rng::new(0x004D_5733_2026_2000),
            time: 0.0,
            real_time: 0.0,
            player_pos: spawn,
            player_vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            grounded: true,
            was_grounded: true,
            crouching: false,
            eye_h: PLAYER_STAND_EYE,
            slide_timer: 0.0,
            slide_cd: 0.0,
            slide_dir: Vec3::ZERO,
            sprint_blend: 0.0,
            lean_blend: 0.0,
            lean_active: 0.0,
            land_punch: 0.0,
            hp: 100.0,
            max_hp: 100.0,
            regen_delay: 0.0,
            heartbeat_timer: 0.0,
            damage_vignette: 0.0,
            damage_dir_angle: 0.0,
            damage_dir_timer: 0.0,
            loadout: Loadout::new(WeaponKind::M4a1),
            ads_blend: 0.0,
            recoil_kick: 0.0,
            weapon_bob: 0.0,
            pump_anim: 0.0,
            frag_throw_cd: 0.0,
            footstep_timer: 0.0,
            player_muzzle_flash: 0.0,
            screen_shake: 0.0,
            move_spread: 0.0,
            reload_mag_sound_played: false,
            killstreak: 0,
            uav_ready: false,
            uav_timer: 0.0,
            uav_sweep_angle: 0.0,
            joy_active: false,
            joy_knob: Vec2::new(0.0, 0.0),
            bots: Vec::with_capacity(24),
            next_bot_id: 1,
            spawned_zones: 0,
            score: 0,
            headshot_toast_timer: 0.0,
            spawn_protection_timer: 0.0,
            projectiles: Vec::with_capacity(48),
            tracers: Vec::with_capacity(48),
            particles: Vec::with_capacity(280),
            decals: Vec::with_capacity(80),
            flashes: Vec::with_capacity(12),
            hitmarker_timer: 0.0,
            hitmarker_kill: false,
            killfeed: Vec::with_capacity(6),
            pending_sounds: Vec::with_capacity(24),
            measured_fps: 30.0,
            gyro_available: false,
            gl_version_label: "GLES 2.0",
            #[cfg(feature = "dev_diagnostics")]
            diag_frame_ms: 33.3,
            #[cfg(feature = "dev_diagnostics")]
            diag_mem_kb: 0,
            events_scratch: Vec::with_capacity(32),
            hitboxes_scratch: Vec::with_capacity(24),
            mission_events_scratch: Vec::with_capacity(16),
            flare_smoke_timer: 0.0,
        }
    }

    /// Attach app-private storage directory and load persisted settings, HUD, and campaign save.
    pub fn init_storage(&mut self, dir: PathBuf) {
        self.settings = GameSettings::load_from(&dir);
        self.hud_cfg = HudConfig::load_from(&dir);
        self.save = CampaignSave::load_from(&dir);
        self.loadout = Loadout::new(self.save.selected_weapon);
        self.storage_dir = Some(dir);
        self.settings_dirty = true;
    }

    pub fn save_settings(&self) {
        if let Some(ref dir) = self.storage_dir {
            let _ = self.settings.save_to(dir);
        }
    }

    pub fn save_hud(&self) {
        if let Some(ref dir) = self.storage_dir {
            let _ = self.hud_cfg.save_to(dir);
        }
    }

    pub fn load_hud(&mut self) {
        if let Some(ref dir) = self.storage_dir {
            self.hud_cfg = HudConfig::load_from(dir);
        }
    }

    pub fn save_campaign(&self) {
        if let Some(ref dir) = self.storage_dir {
            let _ = self.save.save_to(dir);
        }
    }

    pub fn open_settings(&mut self) {
        if !matches!(self.screen, Screen::Settings | Screen::HudEditor) {
            self.prev_screen = self.screen;
        }
        self.screen = Screen::Settings;
        self.push_sound(SoundEvent::UiClick);
    }

    pub fn open_hud_editor(&mut self) {
        if !matches!(self.screen, Screen::Settings | Screen::HudEditor) {
            self.prev_screen = self.screen;
        }
        self.screen = Screen::HudEditor;
        self.push_sound(SoundEvent::UiClick);
    }

    pub fn close_subscreen(&mut self) {
        self.save_settings();
        self.screen = self.prev_screen;
        self.push_sound(SoundEvent::UiClick);
    }

    pub fn start_campaign_from_zone(&mut self, zone: u8) {
        let z = zone.clamp(1, 4);
        self.map.reset_destructibles();
        let (spawn, yaw) = Map::zone_spawn_point(z);
        self.player_pos = spawn;
        self.player_vel = Vec3::ZERO;
        self.yaw = yaw;
        self.pitch = 0.0;
        self.grounded = true;
        self.was_grounded = true;
        self.crouching = false;
        self.eye_h = PLAYER_STAND_EYE;
        self.slide_timer = 0.0;
        self.slide_cd = 0.0;
        self.sprint_blend = 0.0;
        self.lean_blend = 0.0;
        self.lean_active = 0.0;
        self.land_punch = 0.0;
        self.hp = self.max_hp;
        self.regen_delay = 0.0;
        self.damage_vignette = 0.0;
        self.damage_dir_timer = 0.0;
        self.loadout = Loadout::new(self.save.selected_weapon);
        self.ads_blend = 0.0;
        self.recoil_kick = 0.0;
        self.pump_anim = 0.0;
        self.frag_throw_cd = 0.0;
        self.player_muzzle_flash = 0.0;
        self.screen_shake = 0.0;
        self.killstreak = 0;
        self.uav_ready = false;
        self.uav_timer = 0.0;
        self.headshot_toast_timer = 0.0;
        self.bots.clear();
        self.projectiles.clear();
        self.tracers.clear();
        self.particles.clear();
        self.decals.clear();
        self.flashes.clear();
        self.killfeed.clear();
        self.hitmarker_timer = 0.0;
        self.score = 0;
        self.spawned_zones = 0;
        self.spawn_protection_timer = 0.0;

        if z >= 4 {
            let _ = self.map.force_breach_door();
        }

        let mut mev = Vec::new();
        self.mission.start_at_zone(z, &mut mev);
        self.apply_mission_events(mev);
        self.screen = Screen::Playing;
    }

    pub fn continue_mission(&mut self) {
        if self.save.has_checkpoint {
            let cp = self.save.checkpoint.clone();
            self.start_campaign_from_zone(cp.zone);
            self.player_pos = cp.pos;
            self.yaw = cp.yaw;
            self.hp = self.max_hp; // full 100 HP on checkpoint load
            self.spawn_protection_timer = 2.5; // 2.5s spawn protection
            if cp.breached {
                let _ = self.map.force_breach_door();
            }
            self.mission.stats.kills = cp.kills;
            self.mission.stats.headshots = cp.headshots;
            self.mission.stats.breaches = cp.breaches;
            self.mission.stats.shots_fired = cp.shots_fired;
            self.mission.stats.shots_hit = cp.shots_hit;
            self.mission.stats.elapsed_secs = cp.elapsed_secs;
        } else {
            self.start_campaign_from_zone(1);
        }
    }

    pub fn restart_from_checkpoint(&mut self) {
        if self.save.has_checkpoint {
            self.continue_mission();
        } else {
            self.start_campaign_from_zone(self.mission.current_zone);
        }
    }

    fn record_checkpoint(&mut self, zone: u8) {
        self.save.has_checkpoint = true;
        self.save.unlocked_zone = self.save.unlocked_zone.max(zone);
        self.save.checkpoint = CheckpointData {
            zone,
            state_id: self.mission.state as u8,
            pos: Map::checkpoint_rear_pos(zone),
            yaw: 0.0,
            breached: !self.map.is_breach_door_alive(),
            intel_secured: self.mission.intel_progress >= 1.0,
            kills: self.mission.stats.kills,
            headshots: self.mission.stats.headshots,
            breaches: self.mission.stats.breaches,
            shots_fired: self.mission.stats.shots_fired,
            shots_hit: self.mission.stats.shots_hit,
            elapsed_secs: self.mission.stats.elapsed_secs,
        };
        self.save_campaign();
        self.loadout.resupply_checkpoint();
        self.hp = self.max_hp;
        self.push_killfeed(format!("CHECKPOINT: ZONE {}", zone), true);
    }

    /// Idempotent: spawns the enemy squad for `zone` at most once per campaign
    /// session (tracked by `spawned_zones`). Used both by Mission Select and by
    /// the continuous ZoneTransition / BreachSequence -> InteriorClear path.
    pub(crate) fn spawn_zone_enemies(&mut self, zone: u8) {
        let bit = 1u8 << (zone.saturating_sub(1).min(3));
        if self.spawned_zones & bit != 0 {
            return; // already spawned this session
        }
        self.spawned_zones |= bit;
        let idx = (zone.saturating_sub(1) as usize).min(3);
        let spawns = self.map.zone_spawns[idx].clone();
        for sp in spawns {
            let id = self.next_bot_id;
            self.next_bot_id += 1;
            self.bots.push(Bot::spawn(id, zone, sp, &mut self.rng));
        }
    }

    pub(crate) fn apply_mission_events(&mut self, events: Vec<MissionEvent>) {
        for ev in events {
            match ev {
                MissionEvent::RadioLine(_, _) => {
                    self.push_sound(SoundEvent::RadioChirp);
                    self.push_sound(SoundEvent::ObjectiveUpdate);
                }
                MissionEvent::ZoneBanner(z) => {
                    self.push_killfeed(MissionState::zone_name(z).to_string(), true);
                }
                MissionEvent::CheckpointSaved(z) => {
                    self.record_checkpoint(z);
                }
                MissionEvent::TriggerBreachExplosion => {
                    self.push_sound(SoundEvent::BreachCharge);
                    self.push_sound(SoundEvent::Explosion(1.0));
                    if let Some((c, sz, mat)) = self.map.force_breach_door() {
                        self.mission.stats.breaches += 1;
                        self.score += 100;
                        self.spawn_debris_burst(c, sz, mat, 32);
                        self.spawn_explosion_fx(c, 5.0);
                        self.screen_shake = 1.0;
                        self.push_killfeed("SAFEHOUSE BREACHED".to_string(), true);
                    }
                }
                MissionEvent::SpawnZoneEnemies(z) => {
                    self.spawn_zone_enemies(z);
                }
                MissionEvent::MissionCompleted => {
                    self.save.missions_completed += 1;
                    self.save.has_checkpoint = false;
                    self.save.unlocked_zone = 4;
                    let t = self.mission.stats.elapsed_secs;
                    if self.save.best_time_secs <= 0.0 || t < self.save.best_time_secs {
                        self.save.best_time_secs = t;
                    }
                    self.save.best_kills = self.save.best_kills.max(self.mission.stats.kills);
                    let (_, rc) = self.mission.stats.rating();
                    self.save.best_rating = self.save.best_rating.max(rc);
                    self.save_campaign();
                    self.screen = Screen::MissionComplete;
                }
            }
        }
    }

    pub fn alive_in_zone(&self, zone: u8) -> usize {
        self.bots.iter().filter(|b| b.alive && b.zone == zone).count()
    }

    pub fn active_look_sensitivity(&self, ads: bool) -> f32 {
        let s = &self.settings.sensitivity;
        if ads {
            match self.loadout.active {
                WeaponKind::M4a1 => s.red_dot * s.ads,
                WeaponKind::Acr => s.tactical_scope * (s.ads / 0.72),
                WeaponKind::Shotgun => s.iron_sight,
                WeaponKind::Rpg => s.ads,
            }
        } else {
            s.hip_fire * s.free_look.max(0.5).min(1.6)
        }
    }

    #[inline]
    pub fn push_sound(&mut self, s: SoundEvent) {
        if self.pending_sounds.len() < 24 {
            self.pending_sounds.push(s);
        }
    }

    pub fn take_sounds(&mut self) -> Vec<SoundEvent> {
        std::mem::take(&mut self.pending_sounds)
    }

    pub fn player_eye(&self) -> Vec3 {
        let right = yaw_right(self.yaw);
        let lean_off = right * (self.lean_blend * 0.42);
        self.player_pos + Vec3::new(0.0, self.eye_h - self.land_punch * 0.14, 0.0) + lean_off
    }

    pub fn current_fov_deg(&self) -> f32 {
        let ads_fov = self.loadout.active.spec().ads_fov_deg;
        let base = BASE_FOV_DEG + self.sprint_blend * 6.5;
        lerp(base, ads_fov, self.ads_blend)
    }

    pub fn camera_roll(&self) -> f32 {
        -self.lean_blend * 0.16
    }

    pub fn camera_transform(&self) -> (Vec3, Vec3) {
        if matches!(
            self.screen,
            Screen::Start | Screen::MissionSelect | Screen::Loadout | Screen::Settings | Screen::HudEditor | Screen::Credits
        ) {
            let ang = self.real_time * 0.18;
            let eye = Vec3::new(ang.sin() * 14.0, 7.6 + (self.real_time * 0.25).sin() * 0.6, 20.0 + ang.cos() * 12.0);
            let target = Vec3::new(0.0, 1.8, 12.0);
            return (eye, target);
        }
        let mut eye = self.player_eye();
        if self.screen_shake > 0.001 {
            let s = self.screen_shake;
            eye.x += (self.real_time * 91.0).sin() * s * 0.095;
            eye.y += (self.real_time * 117.0).cos() * s * 0.095;
        }
        let fwd = yaw_pitch_forward(self.yaw, clamp(self.pitch + self.recoil_kick * 0.45, -1.42, 1.42));
        (eye, eye + fwd)
    }

    pub fn step(&mut self, real_dt_raw: f32, input: &FrameInput) {
        let real_dt = clamp(real_dt_raw, 0.0, 0.05);
        #[cfg(feature = "dev_diagnostics")]
        {
            self.diag_frame_ms = lerp(self.diag_frame_ms, real_dt_raw * 1000.0, 0.12);
        }
        self.real_time += real_dt;
        self.spawn_protection_timer = (self.spawn_protection_timer - real_dt).max(0.0);

        // Ambient green extraction smoke plume
        self.flare_smoke_timer -= real_dt;
        if self.flare_smoke_timer <= 0.0 {
            self.flare_smoke_timer = 0.22;
            let fp = self.map.extraction_pos + Vec3::new(0.0, 0.35, 0.0);
            self.particles.push(Particle {
                pos: fp,
                vel: Vec3::new(self.rng.range(-0.35, 0.35), self.rng.range(1.6, 2.8), self.rng.range(-0.35, 0.35)),
                size: self.rng.range(0.35, 0.65),
                color: [0.22, 0.88, 0.38, 0.58],
                life: 2.2,
                max_life: 2.2,
                gravity: -0.35,
            });
        }

        if self.screen != Screen::Playing {
            self.update_effects(real_dt);
            return;
        }

        if input.pause_pressed {
            self.screen = Screen::Paused;
            self.push_sound(SoundEvent::UiClick);
            return;
        }

        // Mission logic ticks with real_dt (handles slow-mo time_scale = 0.35x during breach)
        let z1 = self.alive_in_zone(1);
        let z2 = self.alive_in_zone(2);
        let z3 = self.alive_in_zone(3);
        let mut mev = std::mem::take(&mut self.mission_events_scratch);
        mev.clear();
        self.mission.update(real_dt, self.player_pos, input.interact_pressed, z1, z2, z3, &mut mev);
        let dt = real_dt * self.mission.time_scale;
        self.time += dt;
        self.apply_mission_events(mev);
        self.mission_events_scratch = Vec::new();
        if self.screen != Screen::Playing {
            return;
        }

        // Camera look (responsive, zero lag)
        self.yaw += input.look_delta.x;
        self.pitch = clamp(self.pitch + input.look_delta.y, -1.35, 1.35);

        // Lean left / right
        self.lean_active = input.lean_dir;
        self.lean_blend = lerp(self.lean_blend, input.lean_dir, (real_dt * 12.0).min(1.0));

        // Crouch & tactical slide
        self.slide_cd = (self.slide_cd - real_dt).max(0.0);
        if input.crouch_toggle {
            self.crouching = !self.crouching;
        }
        if input.slide_pressed && self.grounded && self.slide_cd <= 0.0 && input.move_axis.y > 0.25 {
            self.slide_timer = 0.48;
            self.slide_cd = 1.05;
            self.crouching = true;
            let fwd = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
            self.slide_dir = fwd;
            self.push_sound(SoundEvent::FootstepConcrete(0.95));
        }

        let target_eye = if self.crouching || self.slide_timer > 0.0 {
            PLAYER_CROUCH_EYE
        } else {
            PLAYER_STAND_EYE
        };
        self.eye_h = lerp(self.eye_h, target_eye, (real_dt * 13.0).min(1.0));
        let player_h = if self.crouching { PLAYER_CROUCH_H } else { PLAYER_STAND_H };

        // Movement: Walk / Sprint / Tactical Sprint / Slide
        let fwd = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = yaw_right(self.yaw);
        let wish = (fwd * input.move_axis.y + right * input.move_axis.x).normalize_or_zero();
        let move_mag = input.move_axis.len().min(1.0);
        let wep_mult = self.loadout.active.spec().move_speed_mult;

        if self.slide_timer > 0.0 {
            self.slide_timer = (self.slide_timer - real_dt).max(0.0);
            self.player_vel.x = self.slide_dir.x * 8.2 * (0.45 + 0.55 * (self.slide_timer / 0.48));
            self.player_vel.z = self.slide_dir.z * 8.2 * (0.45 + 0.55 * (self.slide_timer / 0.48));
        } else {
            let mut max_speed = if self.crouching {
                3.4
            } else if input.sprint {
                8.2
            } else {
                5.9
            } * wep_mult;
            if input.ads {
                max_speed *= 0.62;
            }
            let target_vel = wish * (max_speed * move_mag);
            let accel = if self.grounded { 14.5 } else { 4.2 };
            let t = (accel * real_dt).min(1.0);
            self.player_vel.x = lerp(self.player_vel.x, target_vel.x, t);
            self.player_vel.z = lerp(self.player_vel.z, target_vel.z, t);
        }

        let sprint_t = if input.sprint && self.slide_timer <= 0.0 && !input.ads && !input.fire {
            1.0
        } else {
            0.0
        };
        self.sprint_blend = lerp(self.sprint_blend, sprint_t, (real_dt * 10.0).min(1.0));

        if input.jump_pressed && self.grounded {
            self.player_vel.y = 6.4;
            self.grounded = false;
            self.crouching = false;
            self.slide_timer = 0.0;
            self.push_sound(SoundEvent::FootstepConcrete(0.85));
        }

        self.was_grounded = self.grounded;
        self.player_vel.y -= 17.5 * dt;
        let next_pos = self.player_pos + self.player_vel * dt;
        let (resolved, grounded) = self.map.resolve_cylinder(next_pos, PLAYER_RADIUS, player_h);
        if grounded && !self.was_grounded && self.player_vel.y < -3.0 {
            self.land_punch = clamp(-self.player_vel.y / 9.0, 0.2, 1.0);
            self.push_sound(SoundEvent::FootstepConcrete(0.9));
        }
        self.player_pos = resolved;
        self.grounded = grounded;
        if grounded && self.player_vel.y < 0.0 {
            self.player_vel.y = 0.0;
        }
        self.land_punch = (self.land_punch - real_dt * 4.2).max(0.0);

        // Footsteps (surface-aware) & weapon bob
        let horiz_speed = (self.player_vel.x * self.player_vel.x + self.player_vel.z * self.player_vel.z).sqrt();
        self.move_spread = clamp(horiz_speed / 6.0, 0.0, 1.0);
        if self.grounded && horiz_speed > 0.7 && self.slide_timer <= 0.0 {
            self.weapon_bob += horiz_speed * real_dt * 1.9;
            self.footstep_timer -= real_dt * (horiz_speed / 4.5);
            if self.footstep_timer <= 0.0 {
                self.footstep_timer = if self.crouching { 0.56 } else if input.sprint { 0.30 } else { 0.42 };
                let vol = if self.crouching { 0.35 } else if input.sprint { 0.85 } else { 0.62 };
                if self.map.is_on_wood(self.player_pos) {
                    self.push_sound(SoundEvent::FootstepWood(vol));
                } else {
                    self.push_sound(SoundEvent::FootstepConcrete(vol));
                }
            }
        } else {
            self.footstep_timer = 0.1;
        }

        // ADS transition
        let ads_target = if input.ads && !self.loadout.is_reloading() && self.sprint_blend < 0.3 {
            1.0
        } else {
            0.0
        };
        self.ads_blend = lerp(self.ads_blend, ads_target, (real_dt * 15.0).min(1.0));

        // Killstreak UAV activation
        if input.uav_pressed && self.uav_ready {
            self.uav_ready = false;
            self.uav_timer = UAV_DURATION_SECS;
            self.uav_sweep_angle = 0.0;
            self.push_sound(SoundEvent::UavSweep);
            self.push_killfeed("UAV ONLINE - SWEEPING".to_string(), true);
        }
        if self.uav_timer > 0.0 {
            self.uav_timer = (self.uav_timer - real_dt).max(0.0);
            self.uav_sweep_angle = (self.uav_sweep_angle + real_dt * 2.2) % std::f32::consts::TAU;
            for b in &mut self.bots {
                b.is_uav_marked = b.alive;
            }
        } else {
            for b in &mut self.bots {
                b.is_uav_marked = false;
            }
        }

        // Weapon timers & switching
        if input.switch_pressed {
            self.loadout.switch_next();
            self.save.selected_weapon = self.loadout.active;
            self.reload_mag_sound_played = false;
            self.push_sound(SoundEvent::WeaponSwitch);
        }
        if input.reload_pressed && self.loadout.start_reload() {
            self.reload_mag_sound_played = false;
            self.push_sound(SoundEvent::ReloadMagOut);
        }
        if self.loadout.is_reloading() && !self.reload_mag_sound_played && self.loadout.reload_progress() > 0.55 {
            self.reload_mag_sound_played = true;
            self.push_sound(SoundEvent::ReloadMagIn);
        }
        if self.loadout.tick(real_dt) {
            self.reload_mag_sound_played = false;
            self.push_sound(SoundEvent::ReloadMagIn);
        }

        self.recoil_kick = lerp(self.recoil_kick, 0.0, (real_dt * 13.0).min(1.0));
        self.pump_anim = (self.pump_anim - real_dt * 2.8).max(0.0);
        self.frag_throw_cd = (self.frag_throw_cd - real_dt).max(0.0);
        self.player_muzzle_flash = (self.player_muzzle_flash - real_dt).max(0.0);
        self.screen_shake = (self.screen_shake - real_dt * 3.8).max(0.0);
        self.damage_vignette = (self.damage_vignette - real_dt * 1.65).max(0.0);
        self.damage_dir_timer = (self.damage_dir_timer - real_dt).max(0.0);
        self.hitmarker_timer = (self.hitmarker_timer - real_dt).max(0.0);
        self.headshot_toast_timer = (self.headshot_toast_timer - real_dt).max(0.0);

        // 4-second health regeneration delay + low-health heartbeat audio
        if self.regen_delay > 0.0 {
            self.regen_delay -= real_dt;
        } else if self.hp > 0.0 && self.hp < self.max_hp {
            self.hp = (self.hp + 15.0 * real_dt).min(self.max_hp);
        }
        if self.hp > 0.0 && self.hp < 38.0 {
            self.heartbeat_timer -= real_dt;
            if self.heartbeat_timer <= 0.0 {
                self.heartbeat_timer = 0.85;
                self.push_sound(SoundEvent::Heartbeat);
            }
        } else {
            self.heartbeat_timer = 0.0;
        }

        // Frag & tactical smoke grenades
        if input.frag_pressed && self.frag_throw_cd <= 0.0 && self.loadout.frags > 0 {
            self.throw_grenade(false);
        }
        if input.tactical_pressed && self.frag_throw_cd <= 0.0 && self.loadout.tacticals > 0 {
            self.throw_grenade(true);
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
                self.reload_mag_sound_played = false;
                self.push_sound(SoundEvent::ReloadMagOut);
            }
        }

        // Update AI bots
        let p_eye = self.player_eye();
        let p_pos = self.player_pos;
        let mut enemy_shots = Vec::new();
        let mut alerts = Vec::new();
        for b in &mut self.bots {
            let (shot, alerted) = update_bot(b, dt, p_eye, p_pos, &self.map, &mut self.rng);
            if alerted {
                alerts.push((b.zone, p_pos));
            }
            if let Some(s) = shot {
                enemy_shots.push((s, b.pos));
            }
        }
        for (z, lp) in alerts {
            alert_squad(&mut self.bots, z, lp);
        }
        separate_bots(&mut self.bots);

        for (shot, bpos) in enemy_shots {
            let dist = bpos.xz_dist(self.player_pos);
            let vol = (1.0 - dist / 36.0).clamp(0.10, 1.0);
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
                weapon: WeaponKind::M4a1,
                pos: shot.origin,
                prev_pos: shot.origin,
                origin_pos: shot.origin,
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

        self.step_all_projectiles(dt);
        self.update_effects(dt);
    }

    fn fire_player_weapon(&mut self) {
        let kind = self.loadout.active;
        let spec = kind.spec();
        self.loadout.current_mut().mag -= 1;
        self.loadout.fire_cd = spec.fire_interval;
        self.mission.stats.shots_fired += 1;
        self.recoil_kick = (self.recoil_kick + spec.recoil_pitch * 3.0).min(0.45);
        self.pitch = clamp(
            self.pitch + spec.recoil_pitch * (1.0 - self.ads_blend * 0.45),
            -1.35,
            1.35,
        );
        self.yaw += self.rng.range(-spec.recoil_yaw, spec.recoil_yaw) * (1.0 - self.ads_blend * 0.4);
        self.player_muzzle_flash = 0.065;
        self.screen_shake = (self.screen_shake
            + match kind {
                WeaponKind::M4a1 => 0.14,
                WeaponKind::Acr => 0.10,
                WeaponKind::Shotgun => 0.48,
                WeaponKind::Rpg => 0.72,
            })
        .min(1.0);

        let eye = self.player_eye();
        let fwd = yaw_pitch_forward(self.yaw, self.pitch);
        let right = yaw_right(self.yaw);
        let muzzle_pos = eye + fwd * 0.55 + right * lerp(0.18, 0.02, self.ads_blend) - Vec3::UP * 0.08;

        // Brass shell casing ejection particle (rifles & shotgun)
        if kind != WeaponKind::Rpg {
            self.particles.push(Particle {
                pos: muzzle_pos + right * 0.06 - fwd * 0.22,
                vel: right * self.rng.range(2.2, 3.6) + Vec3::UP * self.rng.range(1.8, 2.8) + self.player_vel * 0.2,
                size: if kind == WeaponKind::Shotgun { 0.048 } else { 0.032 },
                color: if kind == WeaponKind::Shotgun {
                    [0.78, 0.18, 0.14, 1.0]
                } else {
                    [0.92, 0.78, 0.28, 1.0]
                },
                life: 0.65,
                max_life: 0.65,
                gravity: 13.0,
            });
        }

        match kind {
            WeaponKind::M4a1 | WeaponKind::Acr => {
                self.push_sound(if kind == WeaponKind::M4a1 {
                    SoundEvent::M4a1Shot
                } else {
                    SoundEvent::AcrShot
                });
                let spread = lerp(spec.spread_hip, spec.spread_ads, self.ads_blend)
                    + self.move_spread * 0.014 * (1.0 - self.ads_blend);
                let dir = apply_spread(fwd, spread, &mut self.rng);
                self.projectiles.push(Projectile {
                    kind: ProjectileKind::Bullet,
                    from_player: true,
                    weapon: kind,
                    pos: eye,
                    prev_pos: muzzle_pos,
                    origin_pos: eye,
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
                        origin_pos: eye,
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
                    origin_pos: eye,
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

    pub fn throw_grenade(&mut self, smoke: bool) {
        if smoke {
            self.loadout.tacticals -= 1;
        } else {
            self.loadout.frags -= 1;
        }
        self.frag_throw_cd = 0.85;
        self.push_sound(SoundEvent::GrenadePin);
        let eye = self.player_eye();
        let fwd = yaw_pitch_forward(self.yaw, self.pitch);
        let launch_dir = (fwd + Vec3::new(0.0, 0.24, 0.0)).normalize_or_zero();
        let start = eye + fwd * 0.55;
        self.projectiles.push(Projectile {
            kind: if smoke { ProjectileKind::Smoke } else { ProjectileKind::Frag },
            from_player: true,
            weapon: WeaponKind::Rpg,
            pos: start,
            prev_pos: start,
            origin_pos: start,
            vel: launch_dir * 16.5 + self.player_vel * 0.3,
            damage: if smoke { 0.0 } else { 140.0 },
            knockback: if smoke { 0.0 } else { 14.0 },
            gravity_scale: 1.15,
            life: if smoke { 1.25 } else { 1.75 },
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
            let keep = step_projectile(&mut self.projectiles[i], dt, &mut self.map, targets, &mut self.events_scratch);
            let now = self.projectiles[i].pos;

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
                    vel: Vec3::new(self.rng.range(-0.5, 0.5), self.rng.range(0.2, 0.9), self.rng.range(-0.5, 0.5)),
                    size: 0.22,
                    color: [0.82, 0.78, 0.70, 0.75],
                    life: 0.45,
                    max_life: 0.45,
                    gravity: -0.5,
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

    pub(crate) fn handle_step_event(&mut self, ev: StepEvent) {
        let max_decals = self.settings.graphics.params().max_decals;
        match ev {
            StepEvent::Impact { pos, normal, mat, penetrated } => {
                // Push persistent bullet hole decal
                self.decals.push(Decal {
                    pos: pos + normal * 0.015,
                    normal,
                    size: if matches!(mat, Material::Wood | Material::Door) { 0.11 } else { 0.085 },
                    life: 16.0,
                });
                if self.decals.len() > max_decals {
                    let drop = self.decals.len() - max_decals;
                    self.decals.drain(0..drop);
                }

                let dist = pos.xz_dist(self.player_pos);
                let vol = (1.0 - dist / 30.0).clamp(0.15, 1.0);
                match mat {
                    Material::Metal | Material::RustedMetal => self.push_sound(SoundEvent::ImpactMetal(vol)),
                    _ => self.push_sound(SoundEvent::ImpactConcrete(vol)),
                }

                let count = if penetrated { 5 } else { 6 };
                let color = match mat {
                    Material::Wood | Material::Door | Material::BreachPanel => [0.64, 0.44, 0.24, 1.0],
                    Material::Metal | Material::RustedMetal => [1.0, 0.82, 0.34, 1.0],
                    _ => [0.76, 0.72, 0.66, 0.92],
                };
                for _ in 0..count {
                    let spread = Vec3::new(self.rng.range(-1.0, 1.0), self.rng.range(-0.2, 1.0), self.rng.range(-1.0, 1.0));
                    self.particles.push(Particle {
                        pos: pos + normal * 0.04,
                        vel: normal * 2.6 + spread * 2.4,
                        size: if matches!(mat, Material::Wood | Material::Door) { 0.085 } else { 0.065 },
                        color,
                        life: self.rng.range(0.18, 0.38),
                        max_life: 0.38,
                        gravity: 11.0,
                    });
                }
            }
            StepEvent::TargetHit { target_id, pos, damage, headshot, knockback, from_player, weapon, source_pos } => {
                if from_player {
                    self.mission.stats.shots_hit += 1;
                    self.hitmarker_timer = 0.22;
                    let mut killed_info = None;
                    let mut hit_zone = 1u8;
                    if let Some(b) = self.bots.iter_mut().find(|b| b.id == target_id && b.alive) {
                        hit_zone = b.zone;
                        let killed = b.on_damaged(damage, knockback);
                        if killed {
                            killed_info = Some(b.callsign);
                        }
                    }
                    alert_squad(&mut self.bots, hit_zone, self.player_pos);
                    if let Some(cs) = killed_info {
                        self.hitmarker_kill = true;
                        self.mission.stats.kills += 1;
                        if headshot {
                            self.mission.stats.headshots += 1;
                            self.headshot_toast_timer = 1.4;
                            self.push_sound(SoundEvent::HeadshotPing);
                        }
                        self.score += if headshot { 150 } else { 100 };
                        self.killstreak += 1;
                        if self.killstreak >= UAV_STREAK_REQ && !self.uav_ready && self.uav_timer <= 0.0 {
                            self.uav_ready = true;
                            self.push_killfeed("UAV READY - TAP RADAR".to_string(), true);
                            self.push_sound(SoundEvent::ObjectiveUpdate);
                        }
                        self.push_sound(SoundEvent::KillConfirm);
                        let hs = if headshot { " HS" } else { "" };
                        self.push_killfeed(format!("[{}]{} {}", weapon.short_tag(), hs, cs), false);
                        self.spawn_blood_burst(pos, 12);
                    } else {
                        self.hitmarker_kill = false;
                        self.push_sound(if headshot { SoundEvent::HeadshotPing } else { SoundEvent::Hitmarker });
                        self.spawn_blood_burst(pos, 6);
                    }
                } else if target_id == 0 {
                    self.damage_player_from(damage, Some(source_pos));
                }
            }
            StepEvent::BlockDestroyed { pos, mat, is_breach_gate } => {
                self.mission.stats.breaches += 1;
                self.score += 60;
                self.push_sound(SoundEvent::WoodBreak);
                self.spawn_debris_burst(pos, Vec3::new(1.8, 2.0, 0.4), mat, 22);
                if is_breach_gate {
                    let mut mev = Vec::new();
                    self.mission.on_breach_door_destroyed(&mut mev);
                    self.apply_mission_events(mev);
                }
            }
            StepEvent::SmokeDeploy { pos } => {
                self.push_sound(SoundEvent::SmokeHiss);
                for _ in 0..26 {
                    self.particles.push(Particle {
                        pos: pos + Vec3::new(self.rng.range(-0.6, 0.6), self.rng.range(0.0, 0.8), self.rng.range(-0.6, 0.6)),
                        vel: Vec3::new(self.rng.range(-1.4, 1.4), self.rng.range(0.5, 1.8), self.rng.range(-1.4, 1.4)),
                        size: self.rng.range(0.65, 1.15),
                        color: [0.80, 0.82, 0.80, 0.78],
                        life: self.rng.range(2.6, 4.5),
                        max_life: 4.5,
                        gravity: -0.18,
                    });
                }
                self.push_killfeed("SMOKE DEPLOYED".to_string(), false);
            }
            StepEvent::FragBounce { .. } => {
                self.push_sound(SoundEvent::GrenadeBounce);
            }
            StepEvent::Explosion { pos, radius, damage, from_player, source_tag, destroyed_blocks } => {
                let dist = pos.xz_dist(self.player_pos);
                let vol = (1.0 - dist / 40.0).clamp(0.25, 1.0);
                self.push_sound(SoundEvent::Explosion(vol));
                self.screen_shake = (self.screen_shake + (1.0 - dist / 18.0).clamp(0.18, 1.0)).min(1.2);
                self.spawn_explosion_fx(pos, radius);

                let mut breached_gate = false;
                for (c, sz, mat, gate) in destroyed_blocks {
                    self.mission.stats.breaches += 1;
                    self.score += 75;
                    self.push_sound(SoundEvent::WoodBreak);
                    self.spawn_debris_burst(c, sz, mat, 26);
                    if gate {
                        breached_gate = true;
                    }
                }
                if breached_gate {
                    let mut mev = Vec::new();
                    self.mission.on_breach_door_destroyed(&mut mev);
                    self.apply_mission_events(mev);
                }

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
                        let away = (center - pos).normalize_or_zero();
                        if b.on_damaged(d, away * 10.5 + Vec3::new(0.0, 4.5, 0.0)) {
                            any_kill = true;
                            self.mission.stats.kills += 1;
                            self.killstreak += 1;
                            if self.killstreak >= UAV_STREAK_REQ && !self.uav_ready && self.uav_timer <= 0.0 {
                                self.uav_ready = true;
                            }
                            self.score += 125;
                            let cs = b.callsign;
                            self.killfeed.push(KillfeedEntry {
                                text: format!("[{}] {}", source_tag, cs),
                                life: 4.5,
                                accent: false,
                            });
                        }
                    }
                }
                if from_player && any_hit {
                    self.hitmarker_timer = 0.26;
                    self.hitmarker_kill = any_kill;
                    self.push_sound(if any_kill { SoundEvent::KillConfirm } else { SoundEvent::Hitmarker });
                }

                let pd = blast_falloff_damage(pos, self.player_eye(), radius * 0.9, damage * 0.36);
                if pd > 2.0 {
                    self.damage_player_from(pd, Some(pos));
                }
            }
        }
    }

    pub fn damage_player(&mut self, amount: f32) {
        self.damage_player_from(amount, None);
    }

    pub fn damage_player_from(&mut self, amount: f32, source: Option<Vec3>) {
        if self.screen != Screen::Playing || self.hp <= 0.0 {
            return;
        }
        if self.spawn_protection_timer > 0.0 {
            return; // spawn protection: never shot immediately on respawn
        }
        self.hp = (self.hp - amount).max(0.0);
        self.regen_delay = REGEN_DELAY_SECS;
        self.damage_vignette = (self.damage_vignette + 0.56).min(1.0);
        self.screen_shake = (self.screen_shake + 0.20).min(0.95);
        if let Some(src) = source {
            let d = (src - self.player_pos).horizontal_xz();
            let world_ang = (-d.x).atan2(-d.z);
            self.damage_dir_angle = world_ang - self.yaw;
            self.damage_dir_timer = 1.25;
        }
        self.push_sound(SoundEvent::PlayerHurt);
        if self.hp <= 0.0 {
            self.killstreak = 0;
            self.screen = Screen::GameOver;
        }
    }

    fn spawn_explosion_fx(&mut self, pos: Vec3, _radius: f32) {
        self.flashes.push(FlashLight {
            pos: pos + Vec3::new(0.0, 0.5, 0.0),
            color: [1.0, 0.62, 0.18],
            intensity: 14.0,
            life: 0.30,
            max_life: 0.30,
        });
        for i in 0..26 {
            let v = Vec3::new(self.rng.range(-1.0, 1.0), self.rng.range(0.15, 1.3), self.rng.range(-1.0, 1.0))
                .normalize_or_zero()
                * self.rng.range(2.5, 10.5);
            let fire = i < 15;
            self.particles.push(Particle {
                pos: pos + Vec3::new(self.rng.range(-0.3, 0.3), self.rng.range(0.0, 0.4), self.rng.range(-0.3, 0.3)),
                vel: v,
                size: if fire { self.rng.range(0.24, 0.52) } else { self.rng.range(0.32, 0.68) },
                color: if fire { [1.0, 0.55 + self.rng.range(0.0, 0.3), 0.12, 0.95] } else { [0.28, 0.26, 0.24, 0.80] },
                life: if fire { self.rng.range(0.22, 0.45) } else { self.rng.range(0.55, 0.95) },
                max_life: if fire { 0.45 } else { 0.95 },
                gravity: if fire { -1.5 } else { -1.1 },
            });
        }
    }

    /// Crisp red blood hit-effect particles + fine mist when a bullet strikes
    /// an enemy. Respects the global particle cap via `update_effects`.
    fn spawn_blood_burst(&mut self, pos: Vec3, count: usize) {
        for _ in 0..count {
            self.particles.push(Particle {
                pos,
                vel: Vec3::new(
                    self.rng.range(-2.5, 2.5),
                    self.rng.range(0.0, 2.5),
                    self.rng.range(-2.5, 2.5),
                ),
                size: self.rng.range(0.07, 0.14),
                color: [0.72, 0.08, 0.10, 0.88], // deep red blood
                life: self.rng.range(0.22, 0.45),
                max_life: 0.45,
                gravity: 14.0,
            });
        }
        // Fine red mist that lingers a little longer.
        for _ in 0..(count / 2) {
            self.particles.push(Particle {
                pos,
                vel: Vec3::new(
                    self.rng.range(-1.2, 1.2),
                    self.rng.range(-0.5, 1.5),
                    self.rng.range(-1.2, 1.2),
                ),
                size: self.rng.range(0.04, 0.09),
                color: [0.85, 0.25, 0.30, 0.55],
                life: self.rng.range(0.4, 0.8),
                max_life: 0.8,
                gravity: 6.0,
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

    pub fn push_killfeed(&mut self, text: String, accent: bool) {
        self.killfeed.push(KillfeedEntry { text, life: 4.5, accent });
        if self.killfeed.len() > 5 {
            self.killfeed.remove(0);
        }
    }

    fn update_effects(&mut self, dt: f32) {
        let max_particles = self.settings.graphics.params().max_particles;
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
        if self.particles.len() > max_particles {
            let excess = self.particles.len() - max_particles;
            self.particles.drain(0..excess);
        }

        for d in &mut self.decals {
            d.life -= dt;
        }
        self.decals.retain(|d| d.life > 0.0);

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
