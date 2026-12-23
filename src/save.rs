//! Versioned campaign save & checkpoint persistence with atomic replacement
//! and corruption fallback.

use std::fs;
use std::path::Path;

use crate::ballistics::WeaponKind;
use crate::config::atomic_write;
use crate::math::Vec3;

pub const SAVE_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointData {
    pub zone: u8,
    pub state_id: u8,
    pub pos: Vec3,
    pub yaw: f32,
    pub breached: bool,
    pub intel_secured: bool,
    pub kills: u32,
    pub headshots: u32,
    pub breaches: u32,
    pub shots_fired: u32,
    pub shots_hit: u32,
    pub elapsed_secs: f32,
}

impl Default for CheckpointData {
    fn default() -> Self {
        Self {
            zone: 1,
            state_id: 0,
            pos: Vec3::new(0.0, 0.0, 50.0),
            yaw: 0.0,
            breached: false,
            intel_secured: false,
            kills: 0,
            headshots: 0,
            breaches: 0,
            shots_fired: 0,
            shots_hit: 0,
            elapsed_secs: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CampaignSave {
    pub version: u32,
    pub has_checkpoint: bool,
    pub checkpoint: CheckpointData,
    pub missions_completed: u32,
    pub best_time_secs: f32,
    pub best_kills: u32,
    pub best_rating: u8, // 0=none, 1=C, 2=B, 3=A, 4=S
    pub unlocked_zone: u8,
    pub selected_weapon: WeaponKind,
}

impl Default for CampaignSave {
    fn default() -> Self {
        Self {
            version: SAVE_VERSION,
            has_checkpoint: false,
            checkpoint: CheckpointData::default(),
            missions_completed: 0,
            best_time_secs: 0.0,
            best_kills: 0,
            best_rating: 0,
            unlocked_zone: 1,
            selected_weapon: WeaponKind::M4a1,
        }
    }
}

impl CampaignSave {
    pub fn serialize(&self) -> String {
        let c = &self.checkpoint;
        format!(
            "version={}\n\
             has_checkpoint={}\n\
             cp_zone={}\ncp_state={}\ncp_pos={:.3},{:.3},{:.3}\ncp_yaw={:.4}\n\
             cp_breached={}\ncp_intel={}\n\
             cp_kills={}\ncp_hs={}\ncp_breaches={}\ncp_fired={}\ncp_hit={}\ncp_time={:.2}\n\
             missions_completed={}\nbest_time={:.2}\nbest_kills={}\nbest_rating={}\n\
             unlocked_zone={}\nselected_weapon={}\n",
            SAVE_VERSION,
            if self.has_checkpoint { 1 } else { 0 },
            c.zone.clamp(1, 4),
            c.state_id,
            c.pos.x,
            c.pos.y,
            c.pos.z,
            c.yaw,
            if c.breached { 1 } else { 0 },
            if c.intel_secured { 1 } else { 0 },
            c.kills,
            c.headshots,
            c.breaches,
            c.shots_fired,
            c.shots_hit,
            c.elapsed_secs.max(0.0),
            self.missions_completed,
            self.best_time_secs.max(0.0),
            self.best_kills,
            self.best_rating.min(4),
            self.unlocked_zone.clamp(1, 4),
            weapon_to_id(self.selected_weapon),
        )
    }

    pub fn deserialize(raw: &str) -> Result<Self, &'static str> {
        if raw.trim().is_empty() {
            return Err("empty save data");
        }
        let mut s = Self::default();
        let mut saw_version = false;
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
                        s.version = n;
                        saw_version = true;
                    }
                }
                "has_checkpoint" => s.has_checkpoint = v == "1",
                "cp_zone" => {
                    if let Ok(z) = v.parse::<u8>() {
                        s.checkpoint.zone = z.clamp(1, 4);
                    }
                }
                "cp_state" => {
                    if let Ok(st) = v.parse::<u8>() {
                        s.checkpoint.state_id = st;
                    }
                }
                "cp_pos" => {
                    let p: Vec<&str> = v.split(',').collect();
                    if p.len() == 3 {
                        if let (Ok(x), Ok(y), Ok(z)) =
                            (p[0].parse::<f32>(), p[1].parse::<f32>(), p[2].parse::<f32>())
                        {
                            if x.is_finite() && y.is_finite() && z.is_finite() {
                                s.checkpoint.pos = Vec3::new(x, y, z);
                            }
                        }
                    }
                }
                "cp_yaw" => {
                    if let Ok(y) = v.parse::<f32>() {
                        if y.is_finite() {
                            s.checkpoint.yaw = y;
                        }
                    }
                }
                "cp_breached" => s.checkpoint.breached = v == "1",
                "cp_intel" => s.checkpoint.intel_secured = v == "1",
                "cp_kills" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.checkpoint.kills = n;
                    }
                }
                "cp_hs" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.checkpoint.headshots = n;
                    }
                }
                "cp_breaches" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.checkpoint.breaches = n;
                    }
                }
                "cp_fired" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.checkpoint.shots_fired = n;
                    }
                }
                "cp_hit" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.checkpoint.shots_hit = n;
                    }
                }
                "cp_time" => {
                    if let Ok(t) = v.parse::<f32>() {
                        if t.is_finite() && t >= 0.0 {
                            s.checkpoint.elapsed_secs = t;
                        }
                    }
                }
                "missions_completed" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.missions_completed = n;
                    }
                }
                "best_time" => {
                    if let Ok(t) = v.parse::<f32>() {
                        if t.is_finite() && t >= 0.0 {
                            s.best_time_secs = t;
                        }
                    }
                }
                "best_kills" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.best_kills = n;
                    }
                }
                "best_rating" => {
                    if let Ok(r) = v.parse::<u8>() {
                        s.best_rating = r.min(4);
                    }
                }
                "unlocked_zone" => {
                    if let Ok(z) = v.parse::<u8>() {
                        s.unlocked_zone = z.clamp(1, 4);
                    }
                }
                "selected_weapon" => {
                    if let Ok(w) = v.parse::<u8>() {
                        s.selected_weapon = weapon_from_id(w);
                    }
                }
                _ => {}
            }
        }
        if !saw_version {
            return Err("corrupt save: missing version header");
        }
        s.version = SAVE_VERSION;
        Ok(s)
    }

    pub fn load_from(dir: &Path) -> Self {
        let primary = dir.join("campaign.sav");
        if let Ok(raw) = fs::read_to_string(&primary) {
            if let Ok(save) = Self::deserialize(&raw) {
                return save;
            }
        }
        let backup = dir.join("campaign.sav.bak");
        if let Ok(raw) = fs::read_to_string(&backup) {
            if let Ok(save) = Self::deserialize(&raw) {
                return save;
            }
        }
        Self::default()
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        atomic_write(dir, "campaign.sav", self.serialize().as_bytes())
    }
}

fn weapon_to_id(w: WeaponKind) -> u8 {
    match w {
        WeaponKind::M4a1 => 0,
        WeaponKind::Acr => 1,
        WeaponKind::Shotgun => 2,
        WeaponKind::Rpg => 3,
    }
}

fn weapon_from_id(id: u8) -> WeaponKind {
    match id {
        1 => WeaponKind::Acr,
        2 => WeaponKind::Shotgun,
        3 => WeaponKind::Rpg,
        _ => WeaponKind::M4a1,
    }
}
