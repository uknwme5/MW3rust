//! Procedural audio synthesizer for gunshots, explosions, reload clicks,
//! footsteps, hitmarkers, wood breaks, wave horns, and UI clicks.

use crate::math::Rng;

pub const SAMPLE_RATE: f32 = 22_050.0;
const MAX_VOICES: usize = 12;

#[derive(Clone, Copy, Debug)]
pub enum SoundEvent {
    RifleShot,
    ShotgunShot,
    RpgLaunch,
    EnemyShot(f32), // volume scale 0..1
    Explosion,
    ReloadClick,
    Footstep(f32), // volume scale
    Hitmarker,
    KillConfirm,
    WoodBreak,
    GrenadePin,
    GrenadeBounce,
    PlayerHurt,
    WaveStart,
    UiClick,
}

#[derive(Clone, Copy)]
struct Voice {
    kind: SoundEvent,
    t: f32,
    duration: f32,
    phase: f32,
    lp: f32,
    gain: f32,
    active: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            kind: SoundEvent::UiClick,
            t: 0.0,
            duration: 0.0,
            phase: 0.0,
            lp: 0.0,
            gain: 0.0,
            active: false,
        }
    }
}

pub struct AudioMixer {
    voices: [Voice; MAX_VOICES],
    next_slot: usize,
    rng: Rng,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioMixer {
    pub fn new() -> Self {
        Self {
            voices: [Voice::default(); MAX_VOICES],
            next_slot: 0,
            rng: Rng::new(0x517C_C1B7_2722_0A95),
        }
    }

    pub fn play(&mut self, event: SoundEvent) {
        let (duration, gain) = match event {
            SoundEvent::RifleShot => (0.14, 0.58),
            SoundEvent::ShotgunShot => (0.32, 0.78),
            SoundEvent::RpgLaunch => (0.48, 0.65),
            SoundEvent::EnemyShot(v) => (0.12, 0.34 * v.clamp(0.05, 1.0)),
            SoundEvent::Explosion => (0.85, 0.92),
            SoundEvent::ReloadClick => (0.20, 0.36),
            SoundEvent::Footstep(v) => (0.075, 0.18 * v.clamp(0.2, 1.0)),
            SoundEvent::Hitmarker => (0.07, 0.42),
            SoundEvent::KillConfirm => (0.14, 0.50),
            SoundEvent::WoodBreak => (0.24, 0.52),
            SoundEvent::GrenadePin => (0.11, 0.35),
            SoundEvent::GrenadeBounce => (0.09, 0.25),
            SoundEvent::PlayerHurt => (0.18, 0.48),
            SoundEvent::WaveStart => (0.65, 0.38),
            SoundEvent::UiClick => (0.045, 0.28),
        };

        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % MAX_VOICES;
        self.voices[slot] = Voice {
            kind: event,
            t: 0.0,
            duration,
            phase: 0.0,
            lp: 0.0,
            gain,
            active: true,
        };
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        let dt = 1.0 / SAMPLE_RATE;
        for sample in out.iter_mut() {
            let mut acc = 0.0f32;
            let white = self.rng.range(-1.0, 1.0);

            for v in &mut self.voices {
                if !v.active {
                    continue;
                }
                let t = v.t;
                if t >= v.duration {
                    v.active = false;
                    continue;
                }
                let env = (1.0 - t / v.duration).max(0.0);
                let s = match v.kind {
                    SoundEvent::RifleShot => {
                        let body = (v.phase).sin() * (-t * 42.0).exp() * 0.7;
                        v.phase += (165.0 - 110.0 * (t / v.duration)) * std::f32::consts::TAU * dt;
                        v.lp += (white - v.lp) * 0.48;
                        let crack = v.lp * (-t * 28.0).exp() * 0.95;
                        (body + crack) * v.gain
                    }
                    SoundEvent::ShotgunShot => {
                        let boom = v.phase.sin() * (-t * 14.0).exp() * 0.95;
                        v.phase += (115.0 - 75.0 * (t / v.duration)) * std::f32::consts::TAU * dt;
                        v.lp += (white - v.lp) * 0.35;
                        let blast = v.lp * (-t * 10.5).exp() * 1.1;
                        // Subtle pump rack tick near end
                        let pump = if t > 0.22 && t < 0.28 {
                            ((t * 1100.0).sin() * 0.22) * (1.0 - (t - 0.22) / 0.06)
                        } else {
                            0.0
                        };
                        (boom + blast + pump) * v.gain
                    }
                    SoundEvent::RpgLaunch => {
                        let thump = (t * 95.0 * std::f32::consts::TAU).sin() * (-t * 16.0).exp() * 0.8;
                        v.lp += (white - v.lp) * (0.20 + 0.12 * env);
                        let whoosh = v.lp * (t / 0.06).min(1.0) * env * 1.05;
                        (thump + whoosh) * v.gain
                    }
                    SoundEvent::EnemyShot(_) => {
                        v.lp += (white - v.lp) * 0.30;
                        let snap = (t * 190.0 * std::f32::consts::TAU).sin() * (-t * 48.0).exp() * 0.4;
                        (v.lp * (-t * 32.0).exp() + snap) * v.gain
                    }
                    SoundEvent::Explosion => {
                        let freq = 68.0 - 44.0 * (t / v.duration);
                        v.phase += freq * std::f32::consts::TAU * dt;
                        let sub = v.phase.sin() * (-t * 4.2).exp() * 1.2;
                        v.lp += (white - v.lp) * (0.12 + 0.22 * (-t * 5.0).exp());
                        let debris = v.lp * (-t * 3.1).exp() * 1.15;
                        (sub + debris) * v.gain
                    }
                    SoundEvent::ReloadClick => {
                        let c1 = if t < 0.045 {
                            white * (-t * 85.0).exp() * 0.6 + (t * 1250.0 * std::f32::consts::TAU).sin() * (-t * 90.0).exp() * 0.5
                        } else {
                            0.0
                        };
                        let c2 = if t > 0.11 && t < 0.18 {
                            let tt = t - 0.11;
                            white * (-tt * 75.0).exp() * 0.7 + (tt * 1650.0 * std::f32::consts::TAU).sin() * (-tt * 80.0).exp() * 0.65
                        } else {
                            0.0
                        };
                        (c1 + c2) * v.gain
                    }
                    SoundEvent::Footstep(_) => {
                        v.lp += (white - v.lp) * 0.14;
                        v.lp * (-t * 48.0).exp() * v.gain * 1.4
                    }
                    SoundEvent::Hitmarker => {
                        // Iconic crisp double tick
                        let t1 = (t * 2600.0 * std::f32::consts::TAU).sin() * (-t * 110.0).exp();
                        let t2 = if t > 0.025 {
                            let tt = t - 0.025;
                            (tt * 3100.0 * std::f32::consts::TAU).sin() * (-tt * 120.0).exp()
                        } else {
                            0.0
                        };
                        (t1 + t2) * 0.75 * v.gain
                    }
                    SoundEvent::KillConfirm => {
                        let a = (t * 1850.0 * std::f32::consts::TAU).sin() * (-t * 45.0).exp();
                        let b = (t * 2780.0 * std::f32::consts::TAU).sin() * (-t * 32.0).exp();
                        (a * 0.6 + b * 0.55) * v.gain
                    }
                    SoundEvent::WoodBreak => {
                        v.lp += (white - v.lp) * 0.42;
                        let snap = (t * 340.0 * std::f32::consts::TAU).sin() * (-t * 25.0).exp() * 0.5;
                        let crackle = if ((t * 180.0) as i32) % 3 == 0 { 1.25 } else { 0.45 };
                        (v.lp * crackle * env + snap) * v.gain
                    }
                    SoundEvent::GrenadePin => {
                        (t * 2900.0 * std::f32::consts::TAU).sin() * (-t * 50.0).exp() * v.gain
                    }
                    SoundEvent::GrenadeBounce => {
                        (t * 420.0 * std::f32::consts::TAU).sin() * (-t * 48.0).exp() * v.gain
                    }
                    SoundEvent::PlayerHurt => {
                        v.lp += (white - v.lp) * 0.16;
                        let thump = (t * 88.0 * std::f32::consts::TAU).sin() * (-t * 22.0).exp();
                        (thump * 0.8 + v.lp * env * 0.5) * v.gain
                    }
                    SoundEvent::WaveStart => {
                        let f = if t < 0.25 { 220.0 } else { 277.18 };
                        v.phase += f * std::f32::consts::TAU * dt;
                        let brass = v.phase.sin() * 0.5 + (v.phase * 2.0).sin() * 0.2;
                        brass * env.min(1.0) * (t / 0.04).min(1.0) * v.gain
                    }
                    SoundEvent::UiClick => {
                        (t * 1450.0 * std::f32::consts::TAU).sin() * (-t * 140.0).exp() * v.gain
                    }
                };
                acc += s;
                v.t += dt;
            }

            // Soft limiter prevents harsh clipping during intense firefights & blasts
            let limited = acc / (1.0 + acc.abs() * 0.55);
            *sample = (limited.clamp(-1.0, 1.0) * 32_767.0) as i16;
        }
    }
}
