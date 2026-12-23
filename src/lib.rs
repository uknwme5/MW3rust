//! MW3rust - lightweight playable 3D tactical FPS inspired by MW3.
//!
//! Pure-Rust engine split into platform-independent simulation (`app`, `map`,
//! `ballistics`, `ai`, `audio`, `textures`, `font`, `math`), dynamic OpenGL ES
//! 2.0 renderer (`renderer`), and Android `NativeActivity` + OpenSL ES backend.

pub mod ai;
pub mod app;
pub mod audio;
pub mod ballistics;
pub mod font;
pub mod map;
pub mod math;
pub mod textures;

#[cfg(target_os = "android")]
pub mod audio_android;
#[cfg(target_os = "android")]
pub mod platform_android;
#[cfg(target_os = "android")]
pub mod renderer;

#[cfg(test)]
mod tests {
    use crate::app::{Game, InputState};
    use crate::ballistics::{
        blast_falloff_damage, step_projectile, Projectile, ProjectileKind, StepEvent,
        TargetHitbox, WeaponKind,
    };
    use crate::map::{Map, Material};
    use crate::math::{Aabb, Vec2, Vec3};

    #[test]
    fn bullet_gravity_drops_trajectory() {
        let mut map = Map::build_compound();
        let mut events = Vec::new();
        // Fire horizontally along the clear open south courtyard (+X)
        let start = Vec3::new(-8.0, 2.2, 15.5);
        let mut p = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::Rifle,
            pos: start,
            prev_pos: start,
            vel: Vec3::new(30.0, 0.0, 0.0),
            damage: 34.0,
            knockback: 2.0,
            gravity_scale: 1.0,
            life: 2.0,
            penetrations_left: 1,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        for _ in 0..20 {
            let alive = step_projectile(&mut p, 0.02, &mut map, &[], &mut events);
            if !alive {
                break;
            }
        }
        assert!(p.pos.y < start.y - 0.5, "bullet should drop due to gravity, got y={}", p.pos.y);
        assert!(p.vel.y < -3.0, "vertical velocity should become negative");
    }

    #[test]
    fn concrete_stops_bullets() {
        let mut map = Map::build_compound();
        // Target placed directly behind the concrete Jersey barrier at z=9.6..10.35, x=-7.4..-3.8
        let target = TargetHitbox {
            id: 77,
            body: Aabb::from_center_size(Vec3::new(-5.6, 0.6, 8.2), Vec3::new(0.8, 1.2, 0.8)),
            head: Aabb::from_center_size(Vec3::new(-5.6, 1.5, 8.2), Vec3::new(0.4, 0.4, 0.4)),
        };
        let mut p = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::Rifle,
            pos: Vec3::new(-5.6, 0.7, 12.0),
            prev_pos: Vec3::new(-5.6, 0.7, 12.0),
            vel: Vec3::new(0.0, 0.0, -90.0),
            damage: 40.0,
            knockback: 2.0,
            gravity_scale: 0.0,
            life: 2.0,
            penetrations_left: 3,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        let mut events = Vec::new();
        let alive = step_projectile(&mut p, 0.08, &mut map, &[target], &mut events);
        assert!(!alive, "concrete barrier must terminate projectile");
        let hit_target = events.iter().any(|e| matches!(e, StepEvent::TargetHit { .. }));
        assert!(!hit_target, "bullet must not pass through concrete barrier");
        let concrete_stop = events.iter().any(|e| {
            matches!(
                e,
                StepEvent::Impact {
                    mat: Material::Concrete,
                    penetrated: false,
                    ..
                }
            )
        });
        assert!(concrete_stop, "expected concrete non-penetrating impact event");
    }

    #[test]
    fn wood_penetration_reduces_damage() {
        let mut map = Map::build_compound();
        // Shoot directly through the wooden crate at (-11.4..-9.9, 0..1.25, 11.2..12.7)
        let crate_idx = map
            .blocks
            .iter()
            .position(|b| b.mat == Material::Wood)
            .expect("map should have wood crate");
        let c = map.blocks[crate_idx].bounds.center();
        let origin = Vec3::new(c.x, c.y, c.z + 2.0);
        let target_pos = Vec3::new(c.x, c.y, c.z - 1.6);
        let target = TargetHitbox {
            id: 42,
            body: Aabb::from_center_size(target_pos, Vec3::new(0.9, 1.4, 0.9)),
            head: Aabb::from_center_size(target_pos + Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.3, 0.3, 0.3)),
        };

        let init_dmg = 40.0;
        let mut p = Projectile {
            kind: ProjectileKind::Bullet,
            from_player: true,
            weapon: WeaponKind::Rifle,
            pos: origin,
            prev_pos: origin,
            vel: Vec3::new(0.0, 0.0, -90.0),
            damage: init_dmg,
            knockback: 2.0,
            gravity_scale: 0.0,
            life: 2.0,
            penetrations_left: 2,
            last_hit_block: usize::MAX,
            blast_radius: 0.0,
        };
        let mut events = Vec::new();
        let mut got_dmg = None;
        let mut penetrated = false;
        for _ in 0..8 {
            let alive = step_projectile(&mut p, 0.02, &mut map, &[target], &mut events);
            for ev in events.drain(..) {
                match ev {
                    StepEvent::Impact { mat: Material::Wood, penetrated: true, .. } => {
                        penetrated = true;
                    }
                    StepEvent::TargetHit { target_id: 42, damage, .. } => {
                        got_dmg = Some(damage);
                    }
                    _ => {}
                }
            }
            if !alive {
                break;
            }
        }
        assert!(penetrated, "bullet should penetrate wooden crate");
        let dmg = got_dmg.expect("penetrating bullet should still hit target behind wood");
        assert!(
            dmg > 0.0 && dmg < init_dmg,
            "damage after wood penetration ({dmg}) should be reduced below initial ({init_dmg})"
        );
    }

    #[test]
    fn explosion_destroys_door_and_breach_panel() {
        let mut map = Map::build_compound();
        let doors_before = map.alive_doors();
        let panels_before = map.alive_breach_panels();
        assert!(doors_before >= 4);
        assert!(panels_before >= 4);

        let door_center = map
            .blocks
            .iter()
            .find(|b| b.mat == Material::Door)
            .unwrap()
            .bounds
            .center();
        let panel_center = map
            .blocks
            .iter()
            .find(|b| b.mat == Material::BreachPanel)
            .unwrap()
            .bounds
            .center();

        let ver0 = map.geometry_version;
        let d_destroyed = map.blast_destructibles(door_center, 3.2);
        let p_destroyed = map.blast_destructibles(panel_center, 3.2);

        assert!(!d_destroyed.is_empty(), "explosion must destroy wooden door");
        assert!(!p_destroyed.is_empty(), "explosion must destroy breachable panel");
        assert!(map.alive_doors() < doors_before);
        assert!(map.alive_breach_panels() < panels_before);
        assert!(map.geometry_version > ver0, "geometry_version must increment for renderer rebuild");
    }

    #[test]
    fn rocket_breaches_wall_and_falls_off_damage() {
        let mut map = Map::build_compound();
        let panel_center = map
            .blocks
            .iter()
            .find(|b| b.mat == Material::BreachPanel)
            .unwrap()
            .bounds
            .center();
        let mut rocket = Projectile {
            kind: ProjectileKind::Rocket,
            from_player: true,
            weapon: WeaponKind::Rpg,
            pos: panel_center + Vec3::new(0.0, 0.0, 3.0),
            prev_pos: panel_center + Vec3::new(0.0, 0.0, 3.0),
            vel: Vec3::new(0.0, 0.0, -30.0),
            damage: 145.0,
            knockback: 16.0,
            gravity_scale: 0.4,
            life: 2.0,
            penetrations_left: 0,
            last_hit_block: usize::MAX,
            blast_radius: 5.5,
        };
        let mut events = Vec::new();
        let mut exploded = false;
        let mut breached_panel = false;
        for _ in 0..20 {
            let alive = step_projectile(&mut rocket, 0.03, &mut map, &[], &mut events);
            for ev in events.drain(..) {
                if let StepEvent::Explosion { destroyed_blocks, .. } = ev {
                    exploded = true;
                    breached_panel = destroyed_blocks.iter().any(|(_, _, m)| *m == Material::BreachPanel);
                }
            }
            if !alive {
                break;
            }
        }
        assert!(exploded, "rocket should detonate against breach panel");
        assert!(breached_panel, "rocket blast should destroy breachable wall panel");

        let near = blast_falloff_damage(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 5.0, 100.0);
        let far = blast_falloff_damage(Vec3::ZERO, Vec3::new(4.2, 0.0, 0.0), 5.0, 100.0);
        let out = blast_falloff_damage(Vec3::ZERO, Vec3::new(6.0, 0.0, 0.0), 5.0, 100.0);
        assert!(near > far && far > 0.0 && out == 0.0);
    }

    #[test]
    fn match_loop_weapons_and_wave_simulation() {
        let mut game = Game::new();
        game.start_new_match();
        assert_eq!(game.wave, 1);
        assert!(game.alive_bots_count() >= 5);

        let inp = InputState {
            move_axis: Vec2::new(0.0, 1.0),
            fire: true,
            ads: true,
            ..Default::default()
        };
        let start_ammo = game.loadout.current().mag;
        for _ in 0..30 {
            game.step(0.016, &inp);
        }
        assert!(game.loadout.current().mag < start_ammo, "firing should consume ammo");
        assert!(game.ads_blend > 0.5, "ADS should tighten smoothly");

        // Switch to shotgun and throw frag
        let sw = InputState {
            switch_pressed: true,
            frag_pressed: true,
            ..Default::default()
        };
        game.step(0.016, &sw);
        assert_eq!(game.loadout.active, WeaponKind::Shotgun);
        assert_eq!(game.loadout.frags, 2);

        // Verify procedural audio renders non-silent output when sound plays
        let mut mixer = crate::audio::AudioMixer::new();
        mixer.play(crate::audio::SoundEvent::Explosion);
        let mut pcm = [0i16; 256];
        mixer.render_i16(&mut pcm);
        assert!(pcm.iter().any(|&s| s != 0), "procedural mixer must emit audio samples");
    }
}
