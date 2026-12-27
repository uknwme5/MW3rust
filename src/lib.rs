//! MW3rust v2.0.0 — Lightweight story-driven 3D tactical FPS in pure Rust.
//!
//! Zero-dependency custom engine featuring:
//! - Four-zone campaign **OPERATION BROKEN IRON** (`mission`, `map`)
//! - P0 `pointerId`-tracked multi-touch with same-finger FIRE + drag aim (`input`)
//! - Persistent versioned settings, customizable HUD editor & saves (`config`, `save`, `ui`)
//! - Monotonic frame pacing (`pacing`)
//! - Rounded/beveled procedural 3D human soldiers, weapons & props (`geometry`, `textures`)
//! - 12-state tactical AI (`ai`) & data-driven ballistics (`ballistics`)
//! - 5-category procedural OpenSL ES audio (`audio`, `audio_android`)
//! - Dynamic OpenGL ES 3.0/2.0 renderer (`renderer`) & `NativeActivity` backend (`platform_android`)

pub mod ai;
pub mod app;
pub mod audio;
pub mod ballistics;
pub mod config;
pub mod font;
pub mod geometry;
pub mod input;
pub mod map;
pub mod math;
pub mod mission;
pub mod models;
pub mod pacing;
pub mod save;
pub mod textures;
pub mod ui;

#[cfg(target_os = "android")]
pub mod audio_android;
#[cfg(target_os = "android")]
pub mod platform_android;
#[cfg(target_os = "android")]
pub mod renderer;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::app::{Game, Screen, REGEN_DELAY_SECS, UAV_STREAK_REQ};
    use crate::audio::{AudioMixer, SoundEvent};
    use crate::ballistics::{
        blast_falloff_damage, range_damage_mult, step_projectile, Projectile, ProjectileKind,
        StepEvent, TargetHitbox, WeaponKind,
    };
    use crate::config::{
        AdsMode, GameSettings, GraphicsPreset, HudConfig, HudElementId, PeekMode,
    };
    use crate::geometry::{push_soldier, push_viewmodel};
    use crate::input::{FrameInput, HudRects, MultiTouchInput, PointerRole};
    use crate::map::{Map, Material};
    use crate::math::{Aabb, Rng, Vec3};
    use crate::mission::{MissionController, MissionState, BREACH_TIME_SCALE};
    use crate::models::load_obj_from_bytes;
    use crate::pacing::{FpsLimit, PacingCalc};
    use crate::save::CampaignSave;
    use crate::textures::{generate_all, TEX_COUNT, TEX_SIZE};

    fn tmp_dir(tag: &str) -> PathBuf {
        let root = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let base = root.join(format!("mw3rust_test_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    // -----------------------------------------------------------------------
    // P0 Multi-Touch Input Acceptance Tests
    // -----------------------------------------------------------------------
    #[test]
    fn multitouch_fire_plus_drag_aim_same_finger() {
        let cfg = HudConfig::default();
        let rects = HudRects::compute(1600.0, 720.0, &cfg);
        let fire = rects.get(HudElementId::Fire);
        let mut inp = MultiTouchInput::new();

        inp.pointer_down(7, fire.cx, fire.cy, &rects, AdsMode::Hold, true, PeekMode::Hold, false);
        assert_eq!(inp.pointer_role(7), Some(PointerRole::FireAndAim));
        assert!(inp.is_firing());

        // Drag the SAME firing finger horizontally and vertically
        inp.pointer_move(7, fire.cx + 80.0, fire.cy - 40.0, &rects, 1.0);
        let f = inp.drain_frame(AdsMode::Hold, true, PeekMode::Hold, false);
        assert!(f.fire, "weapon must remain firing while dragging fire finger");
        assert!(f.look_delta.x.abs() > 0.05, "horizontal drag must rotate yaw");
        assert!(f.look_delta.y.abs() > 0.02, "vertical drag must rotate pitch");

        // Releasing that finger stops firing
        inp.pointer_up(7);
        let f2 = inp.drain_frame(AdsMode::Hold, true, PeekMode::Hold, false);
        assert!(!f2.fire, "releasing fire finger must stop firing");
    }

    #[test]
    fn multitouch_four_simultaneous_fingers_and_release_order() {
        let cfg = HudConfig::default();
        let rects = HudRects::compute(1600.0, 720.0, &cfg);
        let fire = rects.get(HudElementId::Fire);
        let ads = rects.get(HudElementId::Ads);
        let crouch = rects.get(HudElementId::Crouch);
        let mut inp = MultiTouchInput::new();

        // Finger 1 (pointerId=10): hold joystick
        inp.pointer_down(10, rects.joy_center.x, rects.joy_center.y, &rects, AdsMode::Hold, true, PeekMode::Hold, false);
        inp.pointer_move(10, rects.joy_center.x, rects.joy_center.y - 60.0, &rects, 1.0);

        // Finger 2 (pointerId=21): hold FIRE and drag horizontally
        inp.pointer_down(21, fire.cx, fire.cy, &rects, AdsMode::Hold, true, PeekMode::Hold, false);
        inp.pointer_move(21, fire.cx + 50.0, fire.cy, &rects, 1.0);

        // Finger 3 (pointerId=33): hold ADS
        inp.pointer_down(33, ads.cx, ads.cy, &rects, AdsMode::Hold, true, PeekMode::Hold, false);

        // Finger 4 (pointerId=44): tap Crouch
        inp.pointer_down(44, crouch.cx, crouch.cy, &rects, AdsMode::Hold, true, PeekMode::Hold, false);

        let f = inp.drain_frame(AdsMode::Hold, true, PeekMode::Hold, false);
        assert!(f.move_axis.y > 0.3, "joystick must stay active");
        assert!(f.fire, "fire must stay active");
        assert!(f.ads, "ADS must stay active");
        assert!(f.crouch_toggle, "crouch action must trigger");
        assert!(f.look_delta.x.abs() > 0.01, "fire drag aim must register");

        // Release Finger 2 first — Fingers 1 & 3 must stay completely unaffected!
        inp.pointer_up(21);
        let f2 = inp.drain_frame(AdsMode::Hold, true, PeekMode::Hold, false);
        assert!(!f2.fire);
        assert!(f2.ads, "releasing fire must NOT cancel ADS");
        assert!(f2.move_axis.y > 0.3, "releasing fire must NOT cancel joystick");

        // ACTION_CANCEL clears everything cleanly
        inp.cancel_all();
        assert_eq!(inp.active_pointer_count(), 0);
        let f3 = inp.drain_frame(AdsMode::Hold, true, PeekMode::Hold, false);
        assert!(!f3.ads && !f3.fire && f3.move_axis.len() < 0.01);
    }

    // -----------------------------------------------------------------------
    // HUD Editor & Settings Persistence Tests
    // -----------------------------------------------------------------------
    #[test]
    fn hud_layout_persistence_and_reset() {
        let dir = tmp_dir("hud");
        let mut cfg = HudConfig::default();
        let fire = cfg.get_mut(HudElementId::Fire);
        fire.nx = 0.80;
        fire.ny = 0.62;
        fire.scale = 1.42;
        fire.opacity = 0.68;
        cfg.get_mut(HudElementId::LeanLeft).visible = false;
        // Attempt hiding required Fire button -> sanitize must keep it visible
        cfg.get_mut(HudElementId::Fire).visible = false;
        cfg.save_to(&dir).unwrap();

        let loaded = HudConfig::load_from(&dir);
        let lf = loaded.get(HudElementId::Fire);
        assert!((lf.nx - 0.80).abs() < 0.01);
        assert!((lf.ny - 0.62).abs() < 0.01);
        assert!((lf.scale - 1.42).abs() < 0.01);
        assert!((lf.opacity - 0.68).abs() < 0.01);
        assert!(lf.visible, "mandatory Fire control must remain visible");
        assert!(!loaded.get(HudElementId::LeanLeft).visible);

        let mut reset = loaded;
        reset.reset_default();
        assert_eq!(reset, HudConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_persistence_migration_and_sanitization() {
        let dir = tmp_dir("settings");
        let mut s = GameSettings::default();
        assert!(!s.gyroscope_enabled, "gyroscope must default to OFF");
        s.fps_limit = FpsLimit::Fps40;
        s.graphics = GraphicsPreset::High;
        s.audio.master = 0.72;
        s.audio.radio = 0.55;
        s.sensitivity.red_dot = 1.15;
        s.ads_mode = AdsMode::Tap;
        s.peek_mode = PeekMode::Tap;
        s.save_to(&dir).unwrap();

        let loaded = GameSettings::load_from(&dir);
        assert_eq!(loaded.fps_limit, FpsLimit::Fps40);
        assert_eq!(loaded.graphics, GraphicsPreset::High);
        assert!((loaded.audio.master - 0.72).abs() < 0.01);
        assert!((loaded.sensitivity.red_dot - 1.15).abs() < 0.01);
        assert_eq!(loaded.ads_mode, AdsMode::Tap);
        assert_eq!(loaded.peek_mode, PeekMode::Tap);

        // v1 migration + invalid NaN/out-of-range sanitization
        let v1_corrupt = "version=1\nvolume=9.5\nsensitivity=1.4\naudio_sfx=NaN\ngyroscope=1\n";
        let migrated = GameSettings::deserialize(v1_corrupt);
        assert_eq!(migrated.version, 2);
        assert!(migrated.audio.master <= 1.0);
        assert!(migrated.audio.sfx.is_finite());
        assert!((migrated.sensitivity.hip_fire - 1.4).abs() < 0.01);
        assert!(!migrated.gyroscope_enabled, "migration must keep gyroscope OFF safely");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_checkpoint_and_corrupt_recovery() {
        let dir = tmp_dir("save");
        let mut sv = CampaignSave::default();
        sv.has_checkpoint = true;
        sv.checkpoint.zone = 3;
        sv.checkpoint.breached = true;
        sv.checkpoint.kills = 9;
        sv.selected_weapon = WeaponKind::Acr;
        sv.save_to(&dir).unwrap();

        let loaded = CampaignSave::load_from(&dir);
        assert!(loaded.has_checkpoint);
        assert_eq!(loaded.checkpoint.zone, 3);
        assert!(loaded.checkpoint.breached);
        assert_eq!(loaded.selected_weapon, WeaponKind::Acr);

        assert!(CampaignSave::deserialize("garbage_no_version").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // -----------------------------------------------------------------------
    // Campaign Mission State Machine Tests
    // -----------------------------------------------------------------------
    #[test]
    fn mission_full_four_zone_progression_and_invalid_transitions() {
        let mut mc = MissionController::default();
        let mut ev = Vec::new();
        assert!(!mc.try_transition(MissionState::MissionComplete), "skipping to complete must be rejected");
        assert!(mc.last_transition_error.is_some());

        mc.start_campaign(&mut ev);
        assert_eq!(mc.state, MissionState::Insertion);

        // Advance past insertion timer
        mc.update(2.0, Vec3::new(0.0, 0.0, 48.0), false, 4, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::ObjectiveActive);

        // Clear Zone 1 patrol
        mc.update(0.1, Vec3::new(0.0, 0.0, 38.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::PatrolCleared);

        // Enter Zone 2 courtyard
        mc.update(0.1, Vec3::new(0.0, 0.0, 27.0), false, 0, 5, 0, &mut ev);
        assert_eq!(mc.state, MissionState::ZoneTransition);

        // Clear courtyard & reach safehouse door
        mc.update(0.1, Vec3::new(0.0, 0.0, 5.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::BreachAvailable);

        // Trigger breach charge
        mc.update(0.1, Vec3::new(0.0, 0.0, 3.0), true, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::BreachSequence);
        assert!((mc.time_scale - BREACH_TIME_SCALE).abs() < 0.01);

        // Run breach sequence to interior clear
        mc.update(1.0, Vec3::new(0.0, 0.0, 2.5), false, 0, 0, 0, &mut ev);
        mc.update(1.2, Vec3::new(0.0, 0.0, 0.0), false, 0, 0, 5, &mut ev);
        assert_eq!(mc.state, MissionState::InteriorClear);
        assert!((mc.time_scale - 1.0).abs() < 0.01);

        // Clear interior -> Intel available
        mc.update(0.1, Vec3::new(0.0, 0.0, -10.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::IntelAvailable);

        // Gather Intel hold timer: stand at terminal until 5.5s bar fills
        let mut intel_dt = 0.0;
        while mc.state == MissionState::IntelAvailable && intel_dt < 10.0 {
            mc.update(0.1, mc.intel_pos, true, 0, 0, 0, &mut ev);
            intel_dt += 0.1;
        }
        assert_eq!(mc.state, MissionState::IntelSecured, "intel gather timer must complete");

        // Exit safehouse north door -> Extraction active
        mc.update(0.1, Vec3::new(0.0, 0.0, -24.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::ExtractionActive);

        // Extraction hold timer: stay on flare until 4.0s countdown completes
        let mut extraction_dt = 0.0;
        while mc.state == MissionState::ExtractionActive && extraction_dt < 10.0 {
            mc.update(0.1, mc.extraction_pos, false, 0, 0, 0, &mut ev);
            extraction_dt += 0.1;
        }
        assert_eq!(mc.state, MissionState::MissionComplete, "extraction timer must complete");
    }

    #[test]
    fn breach_changes_actual_map_collision_state() {
        let mut map = Map::build_campaign();
        assert!(map.is_breach_door_alive());
        let ver0 = map.geometry_version;
        let removed = map.force_breach_door();
        assert!(removed.is_some());
        assert!(!map.is_breach_door_alive());
        assert!(map.geometry_version > ver0);
        // Line of sight now passes straight through breached doorway!
        assert!(map.has_line_of_sight(Vec3::new(0.0, 1.4, 4.0), Vec3::new(0.0, 1.4, -2.0)));
    }

    // -----------------------------------------------------------------------
    // Ballistics, Weapons, Regen & Killstreak Tests
    // -----------------------------------------------------------------------
    #[test]
    fn bullet_gravity_concrete_stop_wood_penetration_and_falloff() {
        let mut map = Map::build_campaign();
        let mut events = Vec::new();
        // 1. Gravity drop in open Zone 1 alley
        let start = Vec3::new(0.0, 2.8, 52.0);
        let mut p = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::M4a1,
            pos: start,
            prev_pos: start,
            origin_pos: start,
            vel: Vec3::new(0.0, 0.0, -35.0),
            damage: 30.0,
            knockback: 2.0,
            gravity_scale: 1.0,
            life: 2.0,
            penetrations_left: 1,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        for _ in 0..18 {
            if !step_projectile(&mut p, 0.02, &mut map, &[], &mut events) {
                break;
            }
        }
        assert!(p.pos.y < start.y - 0.35);

        // 2. Concrete Jersey barrier at (-6.8..-3.2, 0..1.12, 43.2..43.9) stops bullets
        let target = TargetHitbox {
            id: 77,
            body: Aabb::from_center_size(Vec3::new(-5.0, 0.6, 41.5), Vec3::new(0.8, 1.2, 0.8)),
            head: Aabb::from_center_size(Vec3::new(-5.0, 1.5, 41.5), Vec3::new(0.4, 0.4, 0.4)),
        };
        let mut cb = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::Acr,
            pos: Vec3::new(-5.0, 0.7, 45.0),
            prev_pos: Vec3::new(-5.0, 0.7, 45.0),
            origin_pos: Vec3::new(-5.0, 0.7, 45.0),
            vel: Vec3::new(0.0, 0.0, -90.0),
            damage: 40.0,
            knockback: 2.0,
            gravity_scale: 0.0,
            life: 1.0,
            penetrations_left: 3,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        events.clear();
        assert!(!step_projectile(&mut cb, 0.06, &mut map, &[target], &mut events));
        assert!(!events.iter().any(|e| matches!(e, StepEvent::TargetHit { .. })));

        // 3. Wood crate penetration reduces damage
        let crate_b = map.blocks.iter().find(|b| b.mat == Material::Wood).unwrap().bounds;
        let cc = crate_b.center();
        let wt = TargetHitbox {
            id: 55,
            body: Aabb::from_center_size(cc + Vec3::new(0.0, 0.0, -1.8), Vec3::new(0.9, 1.4, 0.9)),
            head: Aabb::from_center_size(cc + Vec3::new(0.0, 0.9, -1.8), Vec3::new(0.3, 0.3, 0.3)),
        };
        let mut wb = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::M4a1,
            pos: cc + Vec3::new(0.0, 0.0, 2.0),
            prev_pos: cc + Vec3::new(0.0, 0.0, 2.0),
            origin_pos: cc + Vec3::new(0.0, 0.0, 2.0),
            vel: Vec3::new(0.0, 0.0, -90.0),
            damage: 40.0,
            knockback: 2.0,
            gravity_scale: 0.0,
            life: 1.0,
            penetrations_left: 2,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        let mut pen_dmg = None;
        for _ in 0..8 {
            events.clear();
            let alive = step_projectile(&mut wb, 0.02, &mut map, &[wt], &mut events);
            for e in &events {
                if let StepEvent::TargetHit { target_id: 55, damage, .. } = e {
                    pen_dmg = Some(*damage);
                }
            }
            if !alive {
                break;
            }
        }
        let d = pen_dmg.expect("bullet must penetrate wood crate");
        assert!(d > 0.0 && d < 40.0);

        // 4. Range & blast falloff
        assert_eq!(range_damage_mult(10.0, 30.0), 1.0);
        assert!(range_damage_mult(60.0, 30.0) < 1.0);
        assert!(blast_falloff_damage(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 5.0, 100.0) > 60.0);
        assert_eq!(blast_falloff_damage(Vec3::ZERO, Vec3::new(6.0, 0.0, 0.0), 5.0, 100.0), 0.0);
    }

    #[test]
    fn combat_arsenal_regen_delay_and_uav_killstreak() {
        let mut g = Game::new();
        g.start_campaign_from_zone(1);
        assert_eq!(g.screen, Screen::Playing);
        assert_eq!(g.loadout.active, WeaponKind::M4a1);

        // Switch through distinct arsenal: M4A1 -> ACR -> M870 -> RPG
        let sw = FrameInput { switch_pressed: true, ..Default::default() };
        g.step(0.016, &sw);
        assert_eq!(g.loadout.active, WeaponKind::Acr);
        g.step(0.016, &sw);
        assert_eq!(g.loadout.active, WeaponKind::Shotgun);
        g.step(0.016, &sw);
        assert_eq!(g.loadout.active, WeaponKind::Rpg);

        // Test 4-second health regeneration delay
        g.damage_player(35.0);
        assert!((g.hp - 65.0).abs() < 0.01);
        assert!((g.regen_delay - REGEN_DELAY_SECS).abs() < 0.01);
        let idle = FrameInput::default();
        for _ in 0..60 {
            g.step(0.05, &idle); // 3.0s elapsed — still delayed
        }
        assert!(g.hp <= 65.5, "health must NOT regenerate before 4s delay");
        for _ in 0..60 {
            g.step(0.05, &idle); // 6.0s total — actively regenerating
        }
        assert!(g.hp > 85.0, "health should regenerate after 4s delay");

        // Test UAV activation after 3-kill streak
        g.killstreak = UAV_STREAK_REQ;
        g.uav_ready = true;
        g.step(0.016, &FrameInput { uav_pressed: true, ..Default::default() });
        assert!(g.uav_timer > 10.0, "UAV sweep should activate");
        assert!(!g.uav_ready);
    }

    // -----------------------------------------------------------------------
    // Score / elimination consistency regression tests
    // Guards against "10 eliminations but SCORE: 0 then MISSION FAILED"-class
    // bugs: eliminations and score must always be updated together, and score
    // must never stay at 0 while kills > 0.
    // -----------------------------------------------------------------------
    #[test]
    fn score_tracks_eliminations_no_zero_score_with_kills() {
        use crate::ai::Bot;
        use crate::ballistics::WeaponKind;
        use crate::math::Vec3;

        let mut g = Game::new();
        g.start_campaign_from_zone(1);

        // Spawn a bot; its hitbox id is what TargetHit.target_id refers to.
        g.bots.push(Bot::spawn(1, 1, Vec3::new(0.0, 0.0, 40.0), &mut g.rng));

        // Fabricate a lethal player hit on the bot — exactly the event
        // `step_projectile` produces and `Game::step` forwards to
        // `handle_step_event`.
        g.handle_step_event(crate::ballistics::StepEvent::TargetHit {
            target_id: 1,
            pos: Vec3::new(0.0, 0.89, 40.0),
            damage: 200.0, // lethal vs zone-1 bot (76 HP)
            headshot: false,
            knockback: Vec3::ZERO,
            from_player: true,
            weapon: WeaponKind::M4a1,
            source_pos: g.player_eye(),
        });

        assert_eq!(g.mission.stats.kills, 1);
        assert_eq!(g.score, 100, "one normal kill must award exactly 100 score");
        assert!(g.score > 0, "score must never stay at 0 when eliminations > 0");

        // A headshot kill awards 150 score.
        g.bots.push(Bot::spawn(2, 1, Vec3::new(0.0, 0.0, 40.0), &mut g.rng));
        g.handle_step_event(crate::ballistics::StepEvent::TargetHit {
            target_id: 2,
            pos: Vec3::new(0.0, 1.7, 40.0),
            damage: 200.0,
            headshot: true,
            knockback: Vec3::ZERO,
            from_player: true,
            weapon: WeaponKind::M4a1,
            source_pos: g.player_eye(),
        });
        assert_eq!(g.mission.stats.kills, 2);
        assert_eq!(g.score, 250, "100 + 150 headshot kill = 250 score");
    }

    #[test]
    fn frame_pacing_textures_geometry_and_audio_mixer() {
        for fps in FpsLimit::ALL {
            let calc = PacingCalc::new(fps);
            let target = calc.target_ns;
            assert!(calc.sleep_ns_for(target / 2) > 0);
            assert_eq!(calc.sleep_ns_for(target + 1000), 0);
        }

        // Procedural 128x128 albedo + normal maps
        let texs = generate_all();
        assert_eq!(texs.len(), TEX_COUNT);
        assert_eq!(texs[0].albedo.len(), TEX_SIZE * TEX_SIZE * 4);
        assert_eq!(texs[0].normal.len(), TEX_SIZE * TEX_SIZE * 4);

        // Detailed human soldier & all 4 viewmodel meshes generate non-trivial topology
        let mut rng = Rng::new(42);
        let bot = crate::ai::Bot::spawn(1, 1, Vec3::ZERO, &mut rng);
        let mut sv = Vec::new();
        push_soldier(&mut sv, &bot, true);
        assert!(sv.len() > 1500, "soldier should have rounded/articulated geometry, got {} verts", sv.len());
        for wk in WeaponKind::ALL {
            let mut wv = Vec::new();
            push_viewmodel(&mut wv, wk, 0.0, 0.0, 0.0, 0.0, false, 0.0, 0.0, 0.0, 0.0, 1);
            assert!(wv.len() > 300, "viewmodel {:?} should have detailed geometry", wk);
        }

        // 5-category procedural audio renders non-silent output
        let mut mixer = AudioMixer::new();
        mixer.play(SoundEvent::HeadshotPing);
        mixer.play(SoundEvent::RadioChirp);
        mixer.play(SoundEvent::Explosion(1.0));
        let mut pcm = [0i16; 256];
        mixer.render_i16(&mut pcm);
        assert!(pcm.iter().any(|&s| s != 0));
    }

    #[test]
    fn obj_mtl_loader_parses_geometry_normals_uvs_and_materials() {
        let obj = b"\
mtllib test_soldier.mtl
o test_part
v 0.0 0.0 0.0
v 1.0 0.0 0.0
v 0.0 1.0 0.0
vt 0.0 0.0
vt 1.0 0.0
vt 0.0 1.0
vn 0.0 0.0 1.0
usemtl matte_fabric
f 1/1/1 2/2/1 3/3/1
";
        let mtl = b"\
newmtl matte_fabric
Kd 0.24 0.27 0.22
Ks 0.02 0.02 0.02
map_Kd fabric_albedo.png
map_Bump fabric_normal.png
";
        let mtl_pairs = vec![("test_soldier.mtl".to_string(), mtl.to_vec())];
        let model = load_obj_from_bytes("test_soldier.obj", obj, Some(&mtl_pairs))
            .expect("embedded .obj/.mtl must parse");

        assert_eq!(model.meshes.len(), 1);
        assert_eq!(model.materials.len(), 1);
        let mat = &model.materials[0];
        assert!((mat.diffuse[1] - 0.27).abs() < 1e-4);
        assert!(mat.diffuse_tex.as_deref() == Some("fabric_albedo.png"));
        assert!(mat.normal_tex.as_deref() == Some("fabric_normal.png"));
        assert!(mat.roughness > 0.8, "matte fabric must be rough");
        assert!(mat.metallic < 0.1, "matte fabric must be dielectric");

        let mesh = &model.meshes[0];
        assert_eq!(mesh.verts.len(), 3);
        assert_eq!(mesh.indices.len(), 3);
        assert!((mesh.verts[0].norm[2] - 1.0).abs() < 1e-4);
        assert!((mesh.verts[1].uv[0] - 1.0).abs() < 1e-4);
        assert!((mesh.verts[0].col[1] - 0.27).abs() < 1e-4);
    }

    // -----------------------------------------------------------------------
    // P0 Zone 3 spawn fix + checkpoint safety tests (v2.1.0)
    // -----------------------------------------------------------------------

    #[test]
    fn zone1_to_zone3_breach_spawns_interior_enemies() {
        let mut game = Game::new();
        let mut ev = Vec::new();

        // Start campaign at Zone 1
        game.mission.start_campaign(&mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));

        // Clear Zone 1 patrol -> PatrolCleared (checkpoint zone 2 saved)
        game.mission
            .update(2.0, Vec3::new(0.0, 0.0, 48.0), false, 4, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));
        assert_eq!(game.mission.state, MissionState::ObjectiveActive);

        game.mission
            .update(0.1, Vec3::new(0.0, 0.0, 38.0), false, 0, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));
        assert_eq!(game.mission.state, MissionState::PatrolCleared);

        // Enter Zone 2 courtyard -> ZoneTransition
        game.mission
            .update(0.1, Vec3::new(0.0, 0.0, 27.0), false, 0, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));
        assert_eq!(game.mission.state, MissionState::ZoneTransition);

        // Reach the safehouse door -> BreachAvailable (checkpoint zone 3 saved)
        game.mission
            .update(0.1, Vec3::new(0.0, 0.0, 5.0), false, 0, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));
        assert_eq!(game.mission.state, MissionState::BreachAvailable);

        // Plant the breach charge at the door -> BreachSequence
        game.player_pos = game.mission.breach_door_pos;
        game.mission
            .update(0.1, game.player_pos, true, 0, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));
        assert_eq!(game.mission.state, MissionState::BreachSequence);

        // Run the breach to explosion -> SpawnZoneEnemies(3) fires
        game.mission
            .update(1.0, game.player_pos, false, 0, 0, 0, &mut ev);
        game.apply_mission_events(std::mem::take(&mut ev));

        // Completing the Zone 3 wall breach must spawn the interior squad.
        assert!(
            game.alive_in_zone(3) > 0,
            "Zone 3 breach must spawn interior enemies"
        );
    }

    #[test]
    fn explosive_breach_door_destruction_still_spawns_zone3() {
        // Regression: blowing the locked door open with an RPG/frag (instead of
        // planting the breach charge) used to skip SpawnZoneEnemies(3), which
        // stalled CLEAR SAFEHOUSE INTERIOR forever in the continuous campaign.
        let mut mc = MissionController::default();
        let mut ev = Vec::new();
        mc.start_campaign(&mut ev);
        mc.update(2.0, Vec3::new(0.0, 0.0, 48.0), false, 4, 0, 0, &mut ev);
        mc.update(0.1, Vec3::new(0.0, 0.0, 38.0), false, 0, 0, 0, &mut ev);
        mc.update(0.1, Vec3::new(0.0, 0.0, 27.0), false, 0, 0, 0, &mut ev);
        mc.update(0.1, Vec3::new(0.0, 0.0, 5.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::BreachAvailable);

        // Door destroyed directly by an explosive — no interact-planted charge.
        ev.clear();
        mc.on_breach_door_destroyed(&mut ev);
        assert_eq!(mc.state, MissionState::BreachSequence);
        assert!(
            ev.contains(&crate::mission::MissionEvent::SpawnZoneEnemies(3)),
            "explosive door destruction must schedule the Zone 3 squad"
        );

        // Slow-mo entry runs out -> InteriorClear, never spawnless.
        mc.update(2.0, Vec3::new(0.0, 0.0, 0.0), false, 0, 0, 0, &mut ev);
        assert_eq!(mc.state, MissionState::InteriorClear);
        assert!(mc.zone3_spawned);

        // Safety net: even a lost spawn event is re-emitted by InteriorClear.
        ev.clear();
        mc.zone3_spawned = false;
        mc.update(0.1, Vec3::new(0.0, 0.0, -10.0), false, 0, 0, 0, &mut ev);
        assert!(
            ev.contains(&crate::mission::MissionEvent::SpawnZoneEnemies(3)),
            "InteriorClear must re-emit the Zone 3 spawn if it was lost"
        );
        assert!(mc.zone3_spawned);
    }

    #[test]
    fn spawn_zone_enemies_is_idempotent() {
        let mut game = Game::new();
        game.spawn_zone_enemies(3);
        let first = game.alive_in_zone(3);
        assert!(first > 0, "spawn_zone_enemies(3) must spawn the squad");
        // Calling again must not double-spawn the zone.
        game.spawn_zone_enemies(3);
        assert_eq!(
            game.alive_in_zone(3),
            first,
            "spawn_zone_enemies must be idempotent per session"
        );
    }

    #[test]
    fn checkpoint_reload_restores_100hp_and_safe_position() {
        let mut game = Game::new();

        // Force the IntelSecured checkpoint path (zone 3 cleared) through
        // record_checkpoint, which must write the SAFE rear position.
        let ev = vec![crate::mission::MissionEvent::CheckpointSaved(4)];
        game.apply_mission_events(ev);

        let cp = &game.save.checkpoint;
        assert!(game.save.has_checkpoint);
        assert_eq!(cp.zone, 4);
        // Checkpoint must be stored at the safe rear of Zone 3, never inside
        // the Zone 4 combat spawn at z = -24.5.
        assert!(
            (cp.pos.z - (-9.0)).abs() < 0.01,
            "checkpoint must store safe Zone 3 rear, got z={}",
            cp.pos.z
        );
        assert!(cp.pos.z > -20.0, "must not store checkpoint inside Zone 4 combat");

        // Now reload that checkpoint.
        game.continue_mission();

        // Full 100 HP restored on checkpoint load.
        assert!((game.hp - 100.0).abs() < 1e-4, "hp must restore to 100");
        // 2.5 seconds of spawn protection granted.
        assert!((game.spawn_protection_timer - 2.5).abs() < 0.01);
        // Player respawns in the safe rear of Zone 3.
        assert!(
            (game.player_pos.z - (-9.0)).abs() < 0.01,
            "checkpoint must respawn in safe Zone 3 rear, got z={}",
            game.player_pos.z
        );
        assert!(
            game.player_pos.z > -20.0,
            "must not respawn inside Zone 4 combat"
        );
    }

    // -----------------------------------------------------------------------
    // Phase 2: generated 3D asset integration tests
    // -----------------------------------------------------------------------

    #[test]
    fn generated_models_and_textures_load_with_valid_geometry() {
        let bundle = crate::models::load_asset_models();
        let models = [
            ("enemy_soldier", &bundle.enemy_soldier),
            ("m4a1_fp", &bundle.m4a1_fp),
            ("acr_fp", &bundle.acr_fp),
            ("m870_fp", &bundle.m870_fp),
            ("rpg_fp", &bundle.rpg_fp),
            ("sandbag_wall", &bundle.sandbag_wall),
            ("ammo_crate", &bundle.ammo_crate),
            ("oil_drum", &bundle.oil_drum),
        ];
        for (name, opt) in models {
            let m = opt.as_ref().unwrap_or_else(|| panic!("missing generated model {name}"));
            let total_verts: usize = m.meshes.iter().map(|mm| mm.verts.len()).sum();
            let total_tris: usize = m.meshes.iter().map(|mm| mm.indices.len() / 3).sum();
            assert!(total_verts > 100, "{name} must have non-trivial geometry");
            assert!(total_tris > 80, "{name} must have real triangulated topology");
            assert!(!m.materials.is_empty(), "{name} must have materials");
            // Verify normals are unit length, UVs finite, and materials reference textures.
            for mesh in &m.meshes {
                for v in &mesh.verts {
                    let nl = (v.norm[0] * v.norm[0] + v.norm[1] * v.norm[1] + v.norm[2] * v.norm[2]).sqrt();
                    assert!((nl - 1.0).abs() < 0.02, "{name} normal not unit: {nl}");
                    assert!(v.uv[0].is_finite() && v.uv[1].is_finite(), "{name} UV not finite");
                }
            }
            for mat in &m.materials {
                assert!(mat.diffuse_tex.is_some(), "{name} material {} missing map_Kd", mat.name);
                assert!(mat.normal_tex.is_some(), "{name} material {} missing map_Bump", mat.name);
            }
        }
        assert_eq!(bundle.textures.len(), 6, "all 6 albedo+normal PNG textures must decode");
        for tex in &bundle.textures {
            assert_eq!(tex.width, 512);
            assert_eq!(tex.height, 512);
            assert_eq!(tex.rgba.len(), 512 * 512 * 4);
        }
    }

    #[test]
    fn generated_soldier_and_viewmodels_match_engine_scale() {
        let bundle = crate::models::load_asset_models();
        let soldier = bundle.enemy_soldier.as_ref().expect("enemy_soldier.obj");
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for mesh in &soldier.meshes {
            for v in &mesh.verts {
                for i in 0..3 {
                    min[i] = min[i].min(v.pos[i]);
                    max[i] = max[i].max(v.pos[i]);
                }
            }
        }
        let height = max[1] - min[1];
        assert!((1.72..=1.90).contains(&height), "soldier height {height} out of 1.72..1.90m");
        assert!(min[1].abs() < 0.06, "soldier feet must be at y=0, got {}", min[1]);
        assert!(min[2] < -0.6, "soldier rifle must extend toward -Z (facing direction)");
        assert!(max[0].abs() < 0.6 && min[0].abs() < 0.6, "soldier width out of range");

        for (name, opt) in [
            ("m4a1_fp", &bundle.m4a1_fp),
            ("acr_fp", &bundle.acr_fp),
            ("m870_fp", &bundle.m870_fp),
            ("rpg_fp", &bundle.rpg_fp),
        ] {
            let m = opt.as_ref().expect(name);
            let mut mn = [f32::INFINITY; 3];
            let mut mx = [f32::NEG_INFINITY; 3];
            for mesh in &m.meshes {
                for v in &mesh.verts {
                    for i in 0..3 {
                        mn[i] = mn[i].min(v.pos[i]);
                        mx[i] = mx[i].max(v.pos[i]);
                    }
                }
            }
            let length = mx[2] - mn[2];
            assert!((0.85..=1.55).contains(&length), "{name} Z length {length} out of range");
            assert!(mn[2] < -0.6, "{name} barrel must point -Z");
            assert!(mx[2] > 0.2, "{name} hands/arms must extend toward +Z camera");
        }
    }
}
