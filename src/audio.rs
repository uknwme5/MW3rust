//! 5-category procedural audio synthesizer with randomized variations,
//! positional attenuation, material footsteps, radio static, headshot chime,
//! low-health heartbeat, breach charge, and subtle urban ambience.

use crate::config::AudioSettings;
use crate::math::Rng;

pub const SAMPLE_RATE: f32 = 22_050.0;
const MAX_VOICES: usize = 16;

#[derive(Clone, Copy, Debug)]
pub enum SoundEvent {
    M4a1Shot,
    AcrShot,
    ShotgunShot,
    RpgLaunch,
    EnemyShot(f32), // distance-attenuated 0..1
    Explosion(f32), // volume/distance scale 0..1
    BreachCharge,
    ReloadMagOut,
    ReloadMagIn,
    WeaponSwitch,
    FootstepConcrete(f32),
    FootstepWood(f32),
    Hitmarker,
    HeadshotPing,
    KillConfirm,
    WoodBreak,
    ImpactConcrete(f32),
    ImpactMetal(f32),
    GrenadePin,
    GrenadeBounce,
    SmokeHiss,
    PlayerHurt,
    Heartbeat,
    RadioChirp,
    ObjectiveUpdate,
    UavSweep,
    UiClick,
}

impl SoundEvent {
    fn category_gain(self, s: &AudioSettings) -> f32 {
        let cat = match self {
            Self::Hitmarker | Self::HeadshotPing | Self::KillConfirm => s.hitmarker,
            Self::RadioChirp | Self::ObjectiveUpdate | Self::UavSweep => s.radio,
            Self::FootstepConcrete(_)
            | Self::FootstepWood(_)
            | Self::SmokeHiss
            | Self::Heartbeat => s.environment,
            _ => s.sfx,
        };
        (s.master * cat).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
struct Voice {
    kind: SoundEvent,
    t: f32,
    duration: f32,
    phase: f32,
    pitch_mul: f32,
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
            pitch_mul: 1.0,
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
    settings: AudioSettings,
    ambient_lp: f32,
    ambient_phase: f32,
    ambient_enabled: bool,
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
            settings: AudioSettings::default(),
            ambient_lp: 0.0,
            ambient_phase: 0.0,
            ambient_enabled: true,
        }
    }

    pub fn set_settings(&mut self, s: AudioSettings) {
        self.settings = s;
        self.settings.sanitize();
    }

    pub fn set_ambient_enabled(&mut self, enabled: bool) {
        self.ambient_enabled = enabled;
    }

    pub fn play(&mut self, event: SoundEvent) {
        let cat_mul = event.category_gain(&self.settings);
        if cat_mul < 0.005 {
            return;
        }
        let (duration, base_gain) = match event {
            SoundEvent::M4a1Shot => (0.14, 0.62),
            SoundEvent::AcrShot => (0.13, 0.56),
            SoundEvent::ShotgunShot => (0.34, 0.84),
            SoundEvent::RpgLaunch => (0.50, 0.68),
            SoundEvent::EnemyShot(v) => (0.12, 0.36 * v.clamp(0.06, 1.0)),
            SoundEvent::Explosion(v) => (0.95, 0.94 * v.clamp(0.25, 1.0)),
            SoundEvent::BreachCharge => (0.55, 0.58),
            SoundEvent::ReloadMagOut => (0.12, 0.34),
            SoundEvent::ReloadMagIn => (0.18, 0.42),
            SoundEvent::WeaponSwitch => (0.11, 0.30),
            SoundEvent::FootstepConcrete(v) => (0.075, 0.22 * v.clamp(0.15, 1.0)),
            SoundEvent::FootstepWood(v) => (0.085, 0.24 * v.clamp(0.15, 1.0)),
            SoundEvent::Hitmarker => (0.07, 0.44),
            SoundEvent::HeadshotPing => (0.16, 0.54),
            SoundEvent::KillConfirm => (0.15, 0.52),
            SoundEvent::WoodBreak => (0.28, 0.56),
            SoundEvent::ImpactConcrete(v) => (0.06, 0.26 * v.clamp(0.1, 1.0)),
            SoundEvent::ImpactMetal(v) => (0.12, 0.30 * v.clamp(0.1, 1.0)),
            SoundEvent::GrenadePin => (0.11, 0.36),
            SoundEvent::GrenadeBounce => (0.09, 0.28),
            SoundEvent::SmokeHiss => (0.65, 0.26),
            SoundEvent::PlayerHurt => (0.19, 0.52),
            SoundEvent::Heartbeat => (0.34, 0.46),
            SoundEvent::RadioChirp => (0.18, 0.34),
            SoundEvent::ObjectiveUpdate => (0.38, 0.38),
            SoundEvent::UavSweep => (0.45, 0.36),
            SoundEvent::UiClick => (0.045, 0.28),
        };

        // Subtle randomized pitch so rapid fire & footsteps feel organic
        let pitch_mul = self.rng.range(0.92, 1.08);
        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % MAX_VOICES;
        self.voices[slot] = Voice {
            kind: event,
            t: 0.0,
            duration,
            phase: 0.0,
            pitch_mul,
            lp: 0.0,
            gain: base_gain * cat_mul,
            active: true,
        };
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        let dt = 1.0 / SAMPLE_RATE;
        let tau = std::f32::consts::TAU;
        let amb_gain = if self.ambient_enabled {
            self.settings.master * self.settings.environment * 0.038
        } else {
            0.0
        };

        for sample in out.iter_mut() {
            let mut acc = 0.0f32;
            let white = self.rng.range(-1.0, 1.0);

            // Subtle overcast urban wind/distant rumble bed
            if amb_gain > 0.001 {
                self.ambient_lp += (white - self.ambient_lp) * 0.014;
                self.ambient_phase += 48.0 * tau * dt;
                let rumble = (self.ambient_phase.sin() * 0.25 + self.ambient_lp * 1.8) * amb_gain;
                acc += rumble;
            }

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
                let pm = v.pitch_mul;
                let s = match v.kind {
                    SoundEvent::M4a1Shot => {
                        let body = v.phase.sin() * (-t * 42.0).exp() * 0.78;
                        v.phase += (178.0 - 118.0 * (t / v.duration)) * pm * tau * dt;
                        v.lp += (white - v.lp) * 0.50;
                        let crack = v.lp * (-t * 28.0).exp() * 1.02;
                        (body + crack) * v.gain
                    }
                    SoundEvent::AcrShot => {
                        let body = v.phase.sin() * (-t * 48.0).exp() * 0.68;
                        v.phase += (205.0 - 135.0 * (t / v.duration)) * pm * tau * dt;
                        v.lp += (white - v.lp) * 0.42;
                        let snap = v.lp * (-t * 36.0).exp() * 0.90;
                        (body + snap) * v.gain
                    }
                    SoundEvent::ShotgunShot => {
                        let boom = v.phase.sin() * (-t * 13.5).exp() * 1.05;
                        v.phase += (118.0 - 78.0 * (t / v.duration)) * pm * tau * dt;
                        v.lp += (white - v.lp) * 0.34;
                        let blast = v.lp * (-t * 10.0).exp() * 1.15;
                        let pump = if t > 0.22 && t < 0.29 {
                            let pt = t - 0.22;
                            ((pt * 1150.0 * pm).sin() * 0.26 + white * 0.22) * (1.0 - pt / 0.07)
                        } else {
                            0.0
                        };
                        (boom + blast + pump) * v.gain
                    }
                    SoundEvent::RpgLaunch => {
                        let thump = (t * 92.0 * pm * tau).sin() * (-t * 16.0).exp() * 0.85;
                        v.lp += (white - v.lp) * (0.20 + 0.14 * env);
                        let whoosh = v.lp * (t / 0.06).min(1.0) * env * 1.08;
                        (thump + whoosh) * v.gain
                    }
                    SoundEvent::EnemyShot(_) => {
                        v.lp += (white - v.lp) * 0.32;
                        let snap = (t * 185.0 * pm * tau).sin() * (-t * 46.0).exp() * 0.44;
                        (v.lp * (-t * 30.0).exp() + snap) * v.gain
                    }
                    SoundEvent::Explosion(_) => {
                        let freq = (66.0 - 44.0 * (t / v.duration)) * pm;
                        v.phase += freq * tau * dt;
                        let sub = v.phase.sin() * (-t * 3.8).exp() * 1.3;
                        v.lp += (white - v.lp) * (0.12 + 0.24 * (-t * 4.5).exp());
                        let debris = v.lp * (-t * 2.8).exp() * 1.18;
                        (sub + debris) * v.gain
                    }
                    SoundEvent::BreachCharge => {
                        let beep = if (t < 0.10) || (t > 0.18 && t < 0.28) || (t > 0.36 && t < 0.48)
                        {
                            (t * 2400.0 * tau).sin() * 0.72
                        } else {
                            0.0
                        };
                        beep * v.gain
                    }
                    SoundEvent::ReloadMagOut => {
                        let c = white * (-t * 95.0).exp() * 0.55
                            + (t * 920.0 * pm * tau).sin() * (-t * 75.0).exp() * 0.50;
                        c * v.gain
                    }
                    SoundEvent::ReloadMagIn => {
                        let c1 = if t < 0.05 {
                            (t * 1450.0 * pm * tau).sin() * (-t * 90.0).exp() * 0.65
                        } else {
                            0.0
                        };
                        let c2 = if t > 0.09 {
                            let tt = t - 0.09;
                            white * (-tt * 80.0).exp() * 0.6
                                + (tt * 1780.0 * pm * tau).sin() * (-tt * 75.0).exp() * 0.70
                        } else {
                            0.0
                        };
                        (c1 + c2) * v.gain
                    }
                    SoundEvent::WeaponSwitch => {
                        v.lp += (white - v.lp) * 0.28;
                        (v.lp * (-t * 50.0).exp()
                            + (t * 620.0 * pm * tau).sin() * (-t * 95.0).exp() * 0.35)
                            * v.gain
                    }
                    SoundEvent::FootstepConcrete(_) => {
                        // Bandpass-ish noise crunch (1.2k-3.5kHz grit) via the
                        // lowpassed noise floor, plus a randomized low heel thump.
                        v.lp += (white - v.lp) * 0.10;
                        let crunch = v.lp * (-t * 60.0).exp() * 1.5;
                        let heel = (t * 115.0 * pm * tau).sin() * (-t * 95.0).exp() * 0.9;
                        (crunch + heel) * v.gain
                    }
                    SoundEvent::FootstepWood(_) => {
                        // Warmer hollow mid-low knock (180-450 Hz), quick decay.
                        let knock = (t * 280.0 * pm * tau).sin() * (-t * 55.0).exp() * 0.85;
                        v.lp += (white - v.lp) * 0.18;
                        let body = v.lp * (-t * 40.0).exp() * 0.5;
                        (knock + body) * v.gain
                    }
                    SoundEvent::Hitmarker => {
                        let t1 = (t * 2600.0 * tau).sin() * (-t * 115.0).exp();
                        let t2 = if t > 0.025 {
                            let tt = t - 0.025;
                            (tt * 3150.0 * tau).sin() * (-tt * 125.0).exp()
                        } else {
                            0.0
                        };
                        (t1 + t2) * 0.78 * v.gain
                    }
                    SoundEvent::HeadshotPing => {
                        let ping = (t * 3650.0 * tau).sin() * (-t * 26.0).exp() * 0.85;
                        let over = (t * 5480.0 * tau).sin() * (-t * 38.0).exp() * 0.45;
                        (ping + over) * v.gain
                    }
                    SoundEvent::KillConfirm => {
                        let a = (t * 1850.0 * tau).sin() * (-t * 42.0).exp();
                        let b = (t * 2780.0 * tau).sin() * (-t * 30.0).exp();
                        (a * 0.62 + b * 0.58) * v.gain
                    }
                    SoundEvent::WoodBreak => {
                        v.lp += (white - v.lp) * 0.44;
                        let snap = (t * 320.0 * pm * tau).sin() * (-t * 24.0).exp() * 0.55;
                        let crackle = if ((t * 190.0) as i32) % 3 == 0 {
                            1.25
                        } else {
                            0.45
                        };
                        (v.lp * crackle * env + snap) * v.gain
                    }
                    SoundEvent::ImpactConcrete(_) => {
                        v.lp += (white - v.lp) * 0.25;
                        v.lp * (-t * 68.0).exp() * v.gain * 1.2
                    }
                    SoundEvent::ImpactMetal(_) => {
                        ((t * 2250.0 * pm * tau).sin() * (-t * 45.0).exp() * 0.7
                            + white * (-t * 120.0).exp() * 0.35)
                            * v.gain
                    }
                    SoundEvent::GrenadePin => (t * 2900.0 * tau).sin() * (-t * 50.0).exp() * v.gain,
                    SoundEvent::GrenadeBounce => {
                        (t * 420.0 * pm * tau).sin() * (-t * 48.0).exp() * v.gain
                    }
                    SoundEvent::SmokeHiss => {
                        v.lp += (white - v.lp) * 0.52;
                        v.lp * env * (t / 0.08).min(1.0) * v.gain
                    }
                    SoundEvent::PlayerHurt => {
                        v.lp += (white - v.lp) * 0.16;
                        let thump = (t * 84.0 * tau).sin() * (-t * 20.0).exp();
                        (thump * 0.85 + v.lp * env * 0.5) * v.gain
                    }
                    SoundEvent::Heartbeat => {
                        let b1 = (t * 58.0 * tau).sin() * (-t * 22.0).exp();
                        let b2 = if t > 0.14 {
                            let tt = t - 0.14;
                            (tt * 52.0 * tau).sin() * (-tt * 24.0).exp() * 0.82
                        } else {
                            0.0
                        };
                        (b1 + b2) * v.gain
                    }
                    SoundEvent::RadioChirp => {
                        let chirp = (t * 1650.0 * tau).sin() * (t / 0.015).min(1.0) * env;
                        let static_burst = white * 0.28 * env;
                        (chirp * 0.52 + static_burst) * v.gain
                    }
                    SoundEvent::ObjectiveUpdate => {
                        let f = if t < 0.16 { 523.25 } else { 659.25 };
                        v.phase += f * tau * dt;
                        v.phase.sin() * env * (t / 0.02).min(1.0) * v.gain * 0.72
                    }
                    SoundEvent::UavSweep => {
                        let freq = 680.0 + 480.0 * (t / v.duration);
                        v.phase += freq * tau * dt;
                        v.phase.sin() * env * (t / 0.04).min(1.0) * v.gain * 0.65
                    }
                    SoundEvent::UiClick => (t * 1450.0 * tau).sin() * (-t * 140.0).exp() * v.gain,
                };
                acc += s;
                v.t += dt;
            }

            let limited = acc / (1.0 + acc.abs() * 0.52);
            *sample = (limited.clamp(-1.0, 1.0) * 32_767.0) as i16;
        }
    }
}
