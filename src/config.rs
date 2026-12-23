//! Versioned persistent settings & customizable HUD layout configuration.
//!
//! Uses a lightweight, zero-dependency, human-readable key=value format with:
//! - Schema version & automatic migration from v1 -> v2
//! - Strict clamping/validation so corrupted values never break gameplay
//! - Atomic write (`tmp -> sync_all -> rename`) for crash safety on Android

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::math::clamp;
use crate::pacing::FpsLimit;

pub const SETTINGS_VERSION: u32 = 2;
pub const HUD_LAYOUT_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsPreset {
    Low,
    Medium,
    High,
}

impl GraphicsPreset {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Low,
            1 => Self::Medium,
            _ => Self::High,
        }
    }

    pub fn as_u32(self) -> u32 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Low,
        }
    }

    pub fn params(self) -> GraphicsParams {
        match self {
            Self::Low => GraphicsParams {
                resolution_scale: 0.72,
                use_mipmaps: false,
                fog_density: 0.85,
                shadow_quality: 0,
                max_dynamic_lights: 2,
                max_particles: 110,
                max_decals: 24,
                post_processing: false,
                draw_distance: 68.0,
                specular_enabled: false,
            },
            Self::Medium => GraphicsParams {
                resolution_scale: 0.86,
                use_mipmaps: true,
                fog_density: 1.0,
                shadow_quality: 1,
                max_dynamic_lights: 3,
                max_particles: 200,
                max_decals: 48,
                post_processing: true,
                draw_distance: 92.0,
                specular_enabled: true,
            },
            Self::High => GraphicsParams {
                resolution_scale: 1.0,
                use_mipmaps: true,
                fog_density: 1.0,
                shadow_quality: 2,
                max_dynamic_lights: 4,
                max_particles: 280,
                max_decals: 80,
                post_processing: true,
                draw_distance: 118.0,
                specular_enabled: true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GraphicsParams {
    pub resolution_scale: f32,
    pub use_mipmaps: bool,
    pub fog_density: f32,
    pub shadow_quality: u8,
    pub max_dynamic_lights: usize,
    pub max_particles: usize,
    pub max_decals: usize,
    pub post_processing: bool,
    pub draw_distance: f32,
    pub specular_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdsMode {
    Hold,
    Tap,
}

impl AdsMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hold => "HOLD",
            Self::Tap => "TAP",
        }
    }
    pub fn toggle(self) -> Self {
        match self {
            Self::Hold => Self::Tap,
            Self::Tap => Self::Hold,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekMode {
    Hold,
    Tap,
}

impl PeekMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hold => "HOLD",
            Self::Tap => "TAP",
        }
    }
    pub fn toggle(self) -> Self {
        match self {
            Self::Hold => Self::Tap,
            Self::Tap => Self::Hold,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSettings {
    pub master: f32,
    pub sfx: f32,
    pub hitmarker: f32,
    pub environment: f32,
    pub radio: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 0.85,
            sfx: 0.90,
            hitmarker: 0.85,
            environment: 0.65,
            radio: 0.92,
        }
    }
}

impl AudioSettings {
    pub fn sanitize(&mut self) {
        self.master = clamp_finite(self.master, 0.0, 1.0, 0.85);
        self.sfx = clamp_finite(self.sfx, 0.0, 1.0, 0.90);
        self.hitmarker = clamp_finite(self.hitmarker, 0.0, 1.0, 0.85);
        self.environment = clamp_finite(self.environment, 0.0, 1.0, 0.65);
        self.radio = clamp_finite(self.radio, 0.0, 1.0, 0.92);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensitivitySettings {
    pub free_look: f32,
    pub hip_fire: f32,
    pub ads: f32,
    pub red_dot: f32,
    pub iron_sight: f32,
    pub tactical_scope: f32,
}

impl Default for SensitivitySettings {
    fn default() -> Self {
        Self {
            free_look: 1.0,
            hip_fire: 1.0,
            ads: 0.72,
            red_dot: 0.65,
            iron_sight: 0.68,
            tactical_scope: 0.50,
        }
    }
}

impl SensitivitySettings {
    pub fn sanitize(&mut self) {
        self.free_look = clamp_finite(self.free_look, 0.2, 2.5, 1.0);
        self.hip_fire = clamp_finite(self.hip_fire, 0.2, 2.5, 1.0);
        self.ads = clamp_finite(self.ads, 0.15, 2.2, 0.72);
        self.red_dot = clamp_finite(self.red_dot, 0.15, 2.2, 0.65);
        self.iron_sight = clamp_finite(self.iron_sight, 0.15, 2.2, 0.68);
        self.tactical_scope = clamp_finite(self.tactical_scope, 0.10, 2.0, 0.50);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameSettings {
    pub version: u32,
    pub fps_limit: FpsLimit,
    pub graphics: GraphicsPreset,
    pub audio: AudioSettings,
    pub sensitivity: SensitivitySettings,
    pub ads_mode: AdsMode,
    pub peek_enabled: bool,
    pub peek_mode: PeekMode,
    pub auto_ads_on_peek: bool,
    pub gyroscope_enabled: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            fps_limit: FpsLimit::Fps30,
            graphics: GraphicsPreset::Medium,
            audio: AudioSettings::default(),
            sensitivity: SensitivitySettings::default(),
            ads_mode: AdsMode::Hold,
            peek_enabled: true,
            peek_mode: PeekMode::Hold,
            auto_ads_on_peek: true,
            gyroscope_enabled: false, // Default OFF per specification
        }
    }
}

impl GameSettings {
    pub fn sanitize(&mut self) {
        self.version = SETTINGS_VERSION;
        self.audio.sanitize();
        self.sensitivity.sanitize();
    }

    pub fn serialize(&self) -> String {
        format!(
            "version={}\nfps_limit={}\ngraphics={}\n\
             audio_master={:.3}\naudio_sfx={:.3}\naudio_hitmarker={:.3}\naudio_env={:.3}\naudio_radio={:.3}\n\
             sens_free={:.3}\nsens_hip={:.3}\nsens_ads={:.3}\nsens_red_dot={:.3}\nsens_iron={:.3}\nsens_scope={:.3}\n\
             ads_mode={}\npeek_enabled={}\npeek_mode={}\nauto_ads_peek={}\ngyroscope={}\n",
            self.version,
            self.fps_limit.as_u32(),
            self.graphics.as_u32(),
            self.audio.master,
            self.audio.sfx,
            self.audio.hitmarker,
            self.audio.environment,
            self.audio.radio,
            self.sensitivity.free_look,
            self.sensitivity.hip_fire,
            self.sensitivity.ads,
            self.sensitivity.red_dot,
            self.sensitivity.iron_sight,
            self.sensitivity.tactical_scope,
            if self.ads_mode == AdsMode::Tap { 1 } else { 0 },
            if self.peek_enabled { 1 } else { 0 },
            if self.peek_mode == PeekMode::Tap { 1 } else { 0 },
            if self.auto_ads_on_peek { 1 } else { 0 },
            if self.gyroscope_enabled { 1 } else { 0 },
        )
    }

    /// Parse settings with v1 -> v2 migration and strict sanitization.
    /// Never panics on malformed or truncated input.
    pub fn deserialize(raw: &str) -> Self {
        let mut s = Self::default();
        let mut loaded_version = 1u32;
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "version" => {
                    if let Ok(n) = v.parse::<u32>() {
                        loaded_version = n;
                    }
                }
                "fps_limit" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.fps_limit = FpsLimit::from_u32(n);
                    }
                }
                "graphics" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.graphics = GraphicsPreset::from_u32(n);
                    }
                }
                "audio_master" | "volume" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.audio.master = f;
                    }
                }
                "audio_sfx" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.audio.sfx = f;
                    }
                }
                "audio_hitmarker" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.audio.hitmarker = f;
                    }
                }
                "audio_env" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.audio.environment = f;
                    }
                }
                "audio_radio" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.audio.radio = f;
                    }
                }
                "sens_free" | "sensitivity" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.free_look = f;
                        if loaded_version < 2 && k == "sensitivity" {
                            // v1 -> v2 migration: scale hip_fire proportionally
                            s.sensitivity.hip_fire = f;
                        }
                    }
                }
                "sens_hip" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.hip_fire = f;
                    }
                }
                "sens_ads" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.ads = f;
                    }
                }
                "sens_red_dot" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.red_dot = f;
                    }
                }
                "sens_iron" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.iron_sight = f;
                    }
                }
                "sens_scope" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.sensitivity.tactical_scope = f;
                    }
                }
                "ads_mode" => {
                    s.ads_mode = if v == "1" || v.eq_ignore_ascii_case("tap") {
                        AdsMode::Tap
                    } else {
                        AdsMode::Hold
                    };
                }
                "peek_enabled" => s.peek_enabled = parse_bool(v, true),
                "peek_mode" => {
                    s.peek_mode = if v == "1" || v.eq_ignore_ascii_case("tap") {
                        PeekMode::Tap
                    } else {
                        PeekMode::Hold
                    };
                }
                "auto_ads_peek" => s.auto_ads_on_peek = parse_bool(v, true),
                "gyroscope" => s.gyroscope_enabled = parse_bool(v, false),
                _ => {}
            }
        }
        // Always enforce current schema version after migration
        if loaded_version < SETTINGS_VERSION {
            s.gyroscope_enabled = false;
        }
        s.sanitize();
        s
    }

    pub fn load_from(dir: &Path) -> Self {
        let p = dir.join("settings.cfg");
        match fs::read_to_string(&p) {
            Ok(raw) => Self::deserialize(&raw),
            Err(_) => {
                // Attempt backup file recovery
                match fs::read_to_string(dir.join("settings.cfg.bak")) {
                    Ok(raw) => Self::deserialize(&raw),
                    Err(_) => Self::default(),
                }
            }
        }
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        let mut clean = self.clone();
        clean.sanitize();
        atomic_write(dir, "settings.cfg", clean.serialize().as_bytes())
    }
}

// ---------------------------------------------------------------------------
// Customizable HUD Layout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudElementId {
    Joystick = 0,
    Fire = 1,
    Ads = 2,
    Reload = 3,
    Jump = 4,
    Crouch = 5,
    Slide = 6,
    LeanLeft = 7,
    LeanRight = 8,
    Frag = 9,
    Tactical = 10,
    Switch = 11,
    Sprint = 12,
    Pause = 13,
    Killstreak = 14,
}

impl HudElementId {
    pub const COUNT: usize = 15;
    pub const ALL: [Self; Self::COUNT] = [
        Self::Joystick,
        Self::Fire,
        Self::Ads,
        Self::Reload,
        Self::Jump,
        Self::Crouch,
        Self::Slide,
        Self::LeanLeft,
        Self::LeanRight,
        Self::Frag,
        Self::Tactical,
        Self::Switch,
        Self::Sprint,
        Self::Pause,
        Self::Killstreak,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Joystick => "joy",
            Self::Fire => "fire",
            Self::Ads => "ads",
            Self::Reload => "reload",
            Self::Jump => "jump",
            Self::Crouch => "crouch",
            Self::Slide => "slide",
            Self::LeanLeft => "lean_l",
            Self::LeanRight => "lean_r",
            Self::Frag => "frag",
            Self::Tactical => "tactical",
            Self::Switch => "switch",
            Self::Sprint => "sprint",
            Self::Pause => "pause",
            Self::Killstreak => "uav",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Joystick => "MOVE STICK",
            Self::Fire => "FIRE",
            Self::Ads => "ADS",
            Self::Reload => "RELOAD",
            Self::Jump => "JUMP",
            Self::Crouch => "CROUCH",
            Self::Slide => "SLIDE",
            Self::LeanLeft => "LEAN L",
            Self::LeanRight => "LEAN R",
            Self::Frag => "FRAG",
            Self::Tactical => "TACTICAL",
            Self::Switch => "SWITCH",
            Self::Sprint => "SPRINT",
            Self::Pause => "PAUSE",
            Self::Killstreak => "UAV",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Whether the player is allowed to hide this element.
    pub fn can_hide(self) -> bool {
        !matches!(self, Self::Joystick | Self::Fire | Self::Pause)
    }
}

/// Normalized position (0..1 of screen width/height), scale multiplier, opacity, visibility.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudElementConfig {
    pub nx: f32,
    pub ny: f32,
    pub scale: f32,
    pub opacity: f32,
    pub visible: bool,
}

impl HudElementConfig {
    pub const fn new(nx: f32, ny: f32, scale: f32, opacity: f32, visible: bool) -> Self {
        Self {
            nx,
            ny,
            scale,
            opacity,
            visible,
        }
    }

    pub fn sanitize(&mut self, id: HudElementId) {
        self.nx = clamp_finite(self.nx, 0.04, 0.96, 0.5);
        self.ny = clamp_finite(self.ny, 0.06, 0.95, 0.5);
        self.scale = clamp_finite(self.scale, 0.60, 1.85, 1.0);
        self.opacity = clamp_finite(self.opacity, 0.25, 1.0, 0.85);
        if !id.can_hide() {
            self.visible = true;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudConfig {
    pub version: u32,
    pub elements: [HudElementConfig; HudElementId::COUNT],
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            version: HUD_LAYOUT_VERSION,
            elements: [
                // Joystick (bottom-left)
                HudElementConfig::new(0.145, 0.72, 1.0, 0.82, true),
                // Fire (right thumb primary, supports same-finger drag aim)
                HudElementConfig::new(0.875, 0.68, 1.15, 0.90, true),
                // ADS (left of fire)
                HudElementConfig::new(0.760, 0.73, 1.0, 0.85, true),
                // Reload (left of ADS)
                HudElementConfig::new(0.665, 0.76, 0.92, 0.82, true),
                // Jump (above fire)
                HudElementConfig::new(0.905, 0.44, 0.95, 0.82, true),
                // Crouch (bottom right below ADS)
                HudElementConfig::new(0.760, 0.88, 0.92, 0.80, true),
                // Slide (between crouch and fire)
                HudElementConfig::new(0.865, 0.88, 0.92, 0.80, true),
                // Lean Left (upper left-right tactical pair)
                HudElementConfig::new(0.115, 0.44, 0.90, 0.78, true),
                // Lean Right
                HudElementConfig::new(0.205, 0.44, 0.90, 0.78, true),
                // Frag grenade
                HudElementConfig::new(0.760, 0.56, 0.90, 0.82, true),
                // Tactical equipment (smoke/flash)
                HudElementConfig::new(0.675, 0.56, 0.90, 0.82, true),
                // Switch weapon (above reload)
                HudElementConfig::new(0.600, 0.88, 0.92, 0.82, true),
                // Tactical Sprint (above joystick)
                HudElementConfig::new(0.145, 0.28, 0.88, 0.78, true),
                // Pause (top right)
                HudElementConfig::new(0.945, 0.09, 0.90, 0.85, true),
                // Killstreak UAV (middle-left edge)
                HudElementConfig::new(0.295, 0.82, 0.92, 0.85, true),
            ],
        }
    }
}

impl HudConfig {
    pub fn get(&self, id: HudElementId) -> HudElementConfig {
        self.elements[id.index()]
    }

    pub fn get_mut(&mut self, id: HudElementId) -> &mut HudElementConfig {
        &mut self.elements[id.index()]
    }

    pub fn reset_default(&mut self) {
        *self = Self::default();
    }

    pub fn sanitize(&mut self) {
        self.version = HUD_LAYOUT_VERSION;
        for id in HudElementId::ALL {
            self.elements[id.index()].sanitize(id);
        }
    }

    pub fn serialize(&self) -> String {
        let mut out = format!("version={}\n", self.version);
        for id in HudElementId::ALL {
            let e = self.elements[id.index()];
            out.push_str(&format!(
                "{}={:.4},{:.4},{:.3},{:.3},{}\n",
                id.key(),
                e.nx,
                e.ny,
                e.scale,
                e.opacity,
                if e.visible { 1 } else { 0 }
            ));
        }
        out
    }

    pub fn deserialize(raw: &str) -> Self {
        let mut cfg = Self::default();
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            if k == "version" {
                if let Ok(n) = v.parse::<u32>() {
                    cfg.version = n;
                }
                continue;
            }
            for id in HudElementId::ALL {
                if k == id.key() {
                    let parts: Vec<&str> = v.split(',').collect();
                    if parts.len() >= 5 {
                        let mut e = cfg.elements[id.index()];
                        if let Ok(x) = parts[0].parse::<f32>() {
                            e.nx = x;
                        }
                        if let Ok(y) = parts[1].parse::<f32>() {
                            e.ny = y;
                        }
                        if let Ok(s) = parts[2].parse::<f32>() {
                            e.scale = s;
                        }
                        if let Ok(o) = parts[3].parse::<f32>() {
                            e.opacity = o;
                        }
                        e.visible = parse_bool(parts[4], true);
                        e.sanitize(id);
                        cfg.elements[id.index()] = e;
                    }
                    break;
                }
            }
        }
        cfg.sanitize();
        cfg
    }

    pub fn load_from(dir: &Path) -> Self {
        let p = dir.join("hud_layout.cfg");
        match fs::read_to_string(&p) {
            Ok(raw) => Self::deserialize(&raw),
            Err(_) => match fs::read_to_string(dir.join("hud_layout.cfg.bak")) {
                Ok(raw) => Self::deserialize(&raw),
                Err(_) => Self::default(),
            },
        }
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        let mut clean = self.clone();
        clean.sanitize();
        atomic_write(dir, "hud_layout.cfg", clean.serialize().as_bytes())
    }
}

// ---------------------------------------------------------------------------
// Shared storage helpers
// ---------------------------------------------------------------------------

fn parse_bool(v: &str, default: bool) -> bool {
    match v.trim() {
        "1" | "true" | "TRUE" | "yes" => true,
        "0" | "false" | "FALSE" | "no" => false,
        _ => default,
    }
}

fn clamp_finite(v: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        clamp(v, lo, hi)
    } else {
        fallback
    }
}

/// Write file atomically using temp file -> sync -> backup -> rename.
pub fn atomic_write(dir: &Path, filename: &str, data: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let target: PathBuf = dir.join(filename);
    let tmp: PathBuf = dir.join(format!("{filename}.tmp"));
    let bak: PathBuf = dir.join(format!("{filename}.bak"));

    {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }

    if target.exists() {
        let _ = fs::copy(&target, &bak);
    }
    fs::rename(&tmp, &target)?;
    Ok(())
}
