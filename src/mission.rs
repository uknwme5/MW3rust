//! OPERATION BROKEN IRON — four-zone story campaign state machine.
//!
//! Enforces strict, validated transitions across all 12 required states:
//!   MissionStart -> Insertion -> ObjectiveActive -> PatrolCleared ->
//!   ZoneTransition -> BreachAvailable -> BreachSequence -> InteriorClear ->
//!   IntelAvailable -> IntelSecured -> ExtractionActive -> MissionComplete

use crate::math::Vec3;

pub const ZONE_1_MAX_Z: f32 = 30.0;
pub const ZONE_2_MAX_Z: f32 = 2.0;
pub const ZONE_3_MAX_Z: f32 = -22.0;
pub const BREACH_INTERACT_RADIUS: f32 = 4.2;
pub const INTEL_INTERACT_RADIUS: f32 = 3.2;
pub const EXTRACTION_RADIUS: f32 = 4.6;
pub const BREACH_TIME_SCALE: f32 = 0.35;
/// Time the player must stay in range of the terminal to gather intel.
pub const INTEL_GATHER_SECS: f32 = 5.5;
/// Time the player must hold the extraction zone before exfiltration completes.
pub const EXTRACTION_HOLD_SECS: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MissionState {
    MissionStart = 0,
    Insertion = 1,
    ObjectiveActive = 2,
    PatrolCleared = 3,
    ZoneTransition = 4,
    BreachAvailable = 5,
    BreachSequence = 6,
    InteriorClear = 7,
    IntelAvailable = 8,
    IntelSecured = 9,
    ExtractionActive = 10,
    MissionComplete = 11,
}

impl MissionState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::MissionStart,
            1 => Self::Insertion,
            2 => Self::ObjectiveActive,
            3 => Self::PatrolCleared,
            4 => Self::ZoneTransition,
            5 => Self::BreachAvailable,
            6 => Self::BreachSequence,
            7 => Self::InteriorClear,
            8 => Self::IntelAvailable,
            9 => Self::IntelSecured,
            10 => Self::ExtractionActive,
            _ => Self::MissionComplete,
        }
    }

    pub fn objective_title(self) -> &'static str {
        match self {
            Self::MissionStart => "OPERATION BROKEN IRON",
            Self::Insertion => "CLEAR INSERTION ALLEY",
            Self::ObjectiveActive => "ELIMINATE PATROL OUTPOST",
            Self::PatrolCleared => "ADVANCE TO MARKET COURTYARD",
            Self::ZoneTransition => "CLEAR COURTYARD TO SAFEHOUSE",
            Self::BreachAvailable => "BREACH SAFEHOUSE ENTRANCE",
            Self::BreachSequence => "BREACH IN PROGRESS",
            Self::InteriorClear => "CLEAR SAFEHOUSE INTERIOR",
            Self::IntelAvailable => "SECURE INTEL TERMINAL",
            Self::IntelSecured => "EXIT THROUGH NORTH DOOR",
            Self::ExtractionActive => "REACH EXTRACTION FLARE",
            Self::MissionComplete => "MISSION COMPLETE",
        }
    }

    pub fn zone_number(self) -> u8 {
        match self {
            Self::MissionStart | Self::Insertion | Self::ObjectiveActive | Self::PatrolCleared => 1,
            Self::ZoneTransition => 2,
            Self::BreachAvailable
            | Self::BreachSequence
            | Self::InteriorClear
            | Self::IntelAvailable
            | Self::IntelSecured => 3,
            Self::ExtractionActive | Self::MissionComplete => 4,
        }
    }

    pub fn zone_name(zone: u8) -> &'static str {
        match zone {
            1 => "ZONE 1 - INSERTION ALLEY",
            2 => "ZONE 2 - MARKET COURTYARD",
            3 => "ZONE 3 - SAFEHOUSE BREACH",
            _ => "ZONE 4 - EXTRACTION POINT",
        }
    }

    /// Strict allowed state transition table.
    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::MissionStart, Self::Insertion)
                | (Self::Insertion, Self::ObjectiveActive)
                | (Self::ObjectiveActive, Self::PatrolCleared)
                | (Self::PatrolCleared, Self::ZoneTransition)
                | (Self::ZoneTransition, Self::BreachAvailable)
                | (Self::BreachAvailable, Self::BreachSequence)
                | (Self::BreachSequence, Self::InteriorClear)
                | (Self::InteriorClear, Self::IntelAvailable)
                | (Self::IntelAvailable, Self::IntelSecured)
                | (Self::IntelSecured, Self::ExtractionActive)
                | (Self::ExtractionActive, Self::MissionComplete)
        )
    }
}

#[derive(Clone, Debug)]
pub struct RadioMessage {
    pub speaker: &'static str,
    pub text: &'static str,
    pub timer: f32,
    pub max_timer: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionEvent {
    RadioLine(&'static str, &'static str),
    ZoneBanner(u8),
    CheckpointSaved(u8),
    TriggerBreachExplosion,
    SpawnZoneEnemies(u8),
    MissionCompleted,
}

#[derive(Clone, Debug)]
pub struct MissionStats {
    pub elapsed_secs: f32,
    pub kills: u32,
    pub headshots: u32,
    pub shots_fired: u32,
    pub shots_hit: u32,
    pub breaches: u32,
}

impl Default for MissionStats {
    fn default() -> Self {
        Self {
            elapsed_secs: 0.0,
            kills: 0,
            headshots: 0,
            shots_fired: 0,
            shots_hit: 0,
            breaches: 0,
        }
    }
}

impl MissionStats {
    pub fn accuracy_pct(&self) -> f32 {
        if self.shots_fired == 0 {
            0.0
        } else {
            ((self.shots_hit as f32 / self.shots_fired as f32) * 100.0).clamp(0.0, 100.0)
        }
    }

    /// Return `(rating_char, rating_code)` where S=4, A=3, B=2, C=1.
    pub fn rating(&self) -> (&'static str, u8) {
        let acc = self.accuracy_pct();
        let fast = self.elapsed_secs <= 160.0;
        let decent = self.elapsed_secs <= 240.0;
        if fast && acc >= 38.0 && self.headshots >= 3 {
            ("S", 4)
        } else if decent && acc >= 26.0 {
            ("A", 3)
        } else if self.elapsed_secs <= 360.0 {
            ("B", 2)
        } else {
            ("C", 1)
        }
    }
}

pub struct MissionController {
    pub state: MissionState,
    pub zone_banner_timer: f32,
    pub current_zone: u8,
    pub checkpoint_toast_timer: f32,
    pub radio: Option<RadioMessage>,
    pub breach_timer: f32,
    pub breach_exploded: bool,
    /// Normalised 0..1 progress for the hold-to-gather intel timer.
    pub intel_progress: f32,
    /// Normalised 0..1 progress for the hold/stay extraction timer.
    pub extraction_progress: f32,
    pub insertion_timer: f32,
    pub zone1_spawned: bool,
    pub zone2_spawned: bool,
    pub zone3_spawned: bool,
    pub zone4_spawned: bool,
    pub breach_door_pos: Vec3,
    pub courtyard_gate_pos: Vec3,
    pub intel_pos: Vec3,
    pub extraction_pos: Vec3,
    pub north_exit_pos: Vec3,
    pub stats: MissionStats,
    pub time_scale: f32,
    pub last_transition_error: Option<&'static str>,
}

impl Default for MissionController {
    fn default() -> Self {
        Self::new(
            Vec3::new(0.0, 1.2, 2.0),
            Vec3::new(0.0, 1.2, 30.0),
            Vec3::new(0.0, 1.2, -13.0),
            Vec3::new(0.0, 1.2, -44.5),
            Vec3::new(0.0, 1.2, -22.0),
        )
    }
}

impl MissionController {
    pub fn new(
        breach_door_pos: Vec3,
        courtyard_gate_pos: Vec3,
        intel_pos: Vec3,
        extraction_pos: Vec3,
        north_exit_pos: Vec3,
    ) -> Self {
        Self {
            state: MissionState::MissionStart,
            zone_banner_timer: 0.0,
            current_zone: 1,
            checkpoint_toast_timer: 0.0,
            radio: None,
            breach_timer: 0.0,
            breach_exploded: false,
            intel_progress: 0.0,
            extraction_progress: 0.0,
            insertion_timer: 0.0,
            zone1_spawned: false,
            zone2_spawned: false,
            zone3_spawned: false,
            zone4_spawned: false,
            breach_door_pos,
            courtyard_gate_pos,
            intel_pos,
            extraction_pos,
            north_exit_pos,
            stats: MissionStats::default(),
            time_scale: 1.0,
            last_transition_error: None,
        }
    }

    pub fn try_transition(&mut self, next: MissionState) -> bool {
        if self.state.can_transition_to(next) {
            self.state = next;
            self.last_transition_error = None;
            true
        } else {
            self.last_transition_error = Some("invalid mission state transition");
            false
        }
    }

    pub fn start_campaign(&mut self, out: &mut Vec<MissionEvent>) {
        *self = Self::new(
            self.breach_door_pos,
            self.courtyard_gate_pos,
            self.intel_pos,
            self.extraction_pos,
            self.north_exit_pos,
        );
        self.try_transition(MissionState::Insertion);
        self.insertion_timer = 1.6;
        self.current_zone = 1;
        self.zone_banner_timer = 3.0;
        self.push_radio(
            "OVERLORD",
            "Vanguard, move from the truck and clear the alley patrol.",
            5.0,
            out,
        );
        out.push(MissionEvent::ZoneBanner(1));
        self.zone1_spawned = true;
        out.push(MissionEvent::SpawnZoneEnemies(1));
    }

    /// Resume directly at a specific campaign zone (used by Mission Selection / Continue).
    pub fn start_at_zone(&mut self, zone: u8, out: &mut Vec<MissionEvent>) {
        self.start_campaign(out);
        let z = zone.clamp(1, 4);
        if z >= 2 {
            self.zone1_spawned = true;
            let _ = self.try_transition(MissionState::ObjectiveActive);
            let _ = self.try_transition(MissionState::PatrolCleared);
            let _ = self.try_transition(MissionState::ZoneTransition);
            self.current_zone = 2;
            self.zone_banner_timer = 3.0;
            self.zone2_spawned = true;
            out.clear();
            self.push_radio(
                "OVERLORD",
                "Move through the courtyard. Watch your surroundings.",
                5.0,
                out,
            );
            out.push(MissionEvent::ZoneBanner(2));
            out.push(MissionEvent::SpawnZoneEnemies(2));
        }
        if z >= 3 {
            let _ = self.try_transition(MissionState::BreachAvailable);
            self.current_zone = 3;
            self.zone_banner_timer = 3.0;
            self.zone3_spawned = true;
            out.clear();
            self.push_radio(
                "OVERLORD",
                "Open the safehouse entrance and secure the intelligence.",
                5.0,
                out,
            );
            out.push(MissionEvent::ZoneBanner(3));
            out.push(MissionEvent::SpawnZoneEnemies(3));
        }
        if z >= 4 {
            let _ = self.try_transition(MissionState::BreachSequence);
            self.breach_exploded = true;
            let _ = self.try_transition(MissionState::InteriorClear);
            let _ = self.try_transition(MissionState::IntelAvailable);
            let _ = self.try_transition(MissionState::IntelSecured);
            self.intel_progress = 1.0;
            self.extraction_progress = 0.0;
            let _ = self.try_transition(MissionState::ExtractionActive);
            self.current_zone = 4;
            self.zone_banner_timer = 3.0;
            self.zone4_spawned = true;
            out.clear();
            self.push_radio(
                "OVERLORD",
                "Extraction is active. Move to the marked location.",
                5.0,
                out,
            );
            out.push(MissionEvent::ZoneBanner(4));
            out.push(MissionEvent::SpawnZoneEnemies(4));
        }
    }

    pub fn push_radio(
        &mut self,
        speaker: &'static str,
        text: &'static str,
        duration: f32,
        out: &mut Vec<MissionEvent>,
    ) {
        self.radio = Some(RadioMessage {
            speaker,
            text,
            timer: duration,
            max_timer: duration,
        });
        out.push(MissionEvent::RadioLine(speaker, text));
    }

    pub fn current_waypoint(&self) -> Option<(Vec3, &'static str)> {
        match self.state {
            MissionState::MissionStart | MissionState::MissionComplete => None,
            MissionState::Insertion | MissionState::ObjectiveActive => {
                Some((Vec3::new(0.0, 1.5, 36.5), "PATROL"))
            }
            MissionState::PatrolCleared => Some((self.courtyard_gate_pos, "COURTYARD")),
            MissionState::ZoneTransition => Some((self.breach_door_pos, "SAFEHOUSE")),
            MissionState::BreachAvailable => Some((self.breach_door_pos, "BREACH")),
            MissionState::BreachSequence => None,
            MissionState::InteriorClear => Some((Vec3::new(0.0, 1.4, -8.5), "CLEAR")),
            MissionState::IntelAvailable => Some((self.intel_pos, "INTEL")),
            MissionState::IntelSecured => Some((self.north_exit_pos, "EXIT")),
            MissionState::ExtractionActive => Some((self.extraction_pos, "EXTRACT")),
        }
    }

    pub fn can_interact_breach(&self, player_pos: Vec3) -> bool {
        self.state == MissionState::BreachAvailable
            && player_pos.xz_dist(self.breach_door_pos) <= BREACH_INTERACT_RADIUS
    }

    pub fn can_interact_intel(&self, player_pos: Vec3) -> bool {
        self.state == MissionState::IntelAvailable
            && player_pos.xz_dist(self.intel_pos) <= INTEL_INTERACT_RADIUS
    }

    pub fn context_prompt(&self, player_pos: Vec3) -> Option<&'static str> {
        if self.can_interact_breach(player_pos) {
            Some("PLANT BREACH CHARGE")
        } else if self.can_interact_intel(player_pos) {
            if self.intel_progress > 0.0 {
                Some("GATHERING INTEL...")
            } else {
                Some("GATHER INTEL")
            }
        } else {
            None
        }
    }

    /// Emit the Zone 3 interior squad exactly once. Used by both the
    /// interact-planted breach and the explosive door-destruction path so
    /// the continuous campaign can never enter InteriorClear spawnless.
    fn ensure_zone3_spawned(&mut self, out: &mut Vec<MissionEvent>) {
        if !self.zone3_spawned {
            self.zone3_spawned = true;
            out.push(MissionEvent::SpawnZoneEnemies(3));
        }
    }

    /// Manually notify breach triggered by explosion (RPG/Frag) on the locked entrance.
    pub fn on_breach_door_destroyed(&mut self, out: &mut Vec<MissionEvent>) {
        if self.state == MissionState::BreachAvailable {
            self.start_breach(out);
            self.breach_exploded = true;
            self.breach_timer = 0.75; // brief dramatic slow-mo entry
            self.ensure_zone3_spawned(out);
        } else if self.state == MissionState::BreachSequence {
            self.breach_exploded = true;
            self.breach_timer = self.breach_timer.min(0.75);
            self.ensure_zone3_spawned(out);
        }
    }

    fn start_breach(&mut self, out: &mut Vec<MissionEvent>) {
        if self.try_transition(MissionState::BreachSequence) {
            self.breach_timer = 1.85;
            self.breach_exploded = false;
            self.time_scale = BREACH_TIME_SCALE;
            self.push_radio(
                "OVERLORD",
                "Charge set! Clearing safehouse on your mark.",
                3.5,
                out,
            );
        }
    }

    /// Advance campaign logic with real unscaled dt.
    /// `alive_in_zone(zone)` must report living enemies assigned to that zone.
    pub fn update(
        &mut self,
        real_dt: f32,
        player_pos: Vec3,
        interact_pressed: bool,
        zone1_alive: usize,
        zone2_alive: usize,
        zone3_alive: usize,
        out: &mut Vec<MissionEvent>,
    ) {
        if self.state == MissionState::MissionStart || self.state == MissionState::MissionComplete {
            self.time_scale = 1.0;
            return;
        }

        self.stats.elapsed_secs += real_dt;
        if self.zone_banner_timer > 0.0 {
            self.zone_banner_timer = (self.zone_banner_timer - real_dt).max(0.0);
        }
        if self.checkpoint_toast_timer > 0.0 {
            self.checkpoint_toast_timer = (self.checkpoint_toast_timer - real_dt).max(0.0);
        }
        if let Some(ref mut r) = self.radio {
            r.timer -= real_dt;
            if r.timer <= 0.0 {
                self.radio = None;
            }
        }

        match self.state {
            MissionState::MissionStart | MissionState::MissionComplete => {}
            MissionState::Insertion => {
                self.insertion_timer -= real_dt;
                if self.insertion_timer <= 0.0 || player_pos.z < 46.5 {
                    let _ = self.try_transition(MissionState::ObjectiveActive);
                }
            }
            MissionState::ObjectiveActive => {
                if self.zone1_spawned && zone1_alive == 0 {
                    if self.try_transition(MissionState::PatrolCleared) {
                        self.push_radio(
                            "OVERLORD",
                            "Alley clear. Move through the courtyard. Watch your surroundings.",
                            5.0,
                            out,
                        );
                        self.checkpoint_toast_timer = 2.6;
                        out.push(MissionEvent::CheckpointSaved(2));
                    }
                }
            }
            MissionState::PatrolCleared => {
                if player_pos.z < ZONE_1_MAX_Z + 1.5 {
                    if self.try_transition(MissionState::ZoneTransition) {
                        self.current_zone = 2;
                        self.zone_banner_timer = 3.0;
                        out.push(MissionEvent::ZoneBanner(2));
                        if !self.zone2_spawned {
                            self.zone2_spawned = true;
                            out.push(MissionEvent::SpawnZoneEnemies(2));
                        }
                    }
                }
            }
            MissionState::ZoneTransition => {
                // Player reaches safehouse approach (either clearing courtyard or flanking smartly to the door)
                if player_pos.z < 9.5 && (zone2_alive == 0 || player_pos.xz_dist(self.breach_door_pos) < 7.0) {
                    if self.try_transition(MissionState::BreachAvailable) {
                        self.current_zone = 3;
                        self.zone_banner_timer = 3.0;
                        out.push(MissionEvent::ZoneBanner(3));
                        self.push_radio(
                            "OVERLORD",
                            "Open the safehouse entrance and secure the intelligence.",
                            5.2,
                            out,
                        );
                        self.checkpoint_toast_timer = 2.6;
                        out.push(MissionEvent::CheckpointSaved(3));
                    }
                }
            }
            MissionState::BreachAvailable => {
                if interact_pressed && self.can_interact_breach(player_pos) {
                    self.start_breach(out);
                }
            }
            MissionState::BreachSequence => {
                self.time_scale = BREACH_TIME_SCALE;
                self.breach_timer -= real_dt;
                if !self.breach_exploded && self.breach_timer <= 1.25 {
                    self.breach_exploded = true;
                    out.push(MissionEvent::TriggerBreachExplosion);
                }
                if self.breach_exploded {
                    self.ensure_zone3_spawned(out);
                }
                if self.breach_timer <= 0.0 {
                    self.time_scale = 1.0;
                    // Safety net: even if the wall was destroyed externally or
                    // timing was skipped, Zone 3 always has its interior squad.
                    self.ensure_zone3_spawned(out);
                    if self.try_transition(MissionState::InteriorClear) {
                        self.push_radio(
                            "OVERLORD",
                            "Clear the safehouse rooms and locate the terminal.",
                            4.5,
                            out,
                        );
                    }
                }
            }
            MissionState::InteriorClear => {
                if !self.zone3_spawned {
                    self.ensure_zone3_spawned(out);
                } else if zone3_alive == 0 {
                    if self.try_transition(MissionState::IntelAvailable) {
                        self.intel_progress = 0.0;
                        self.push_radio(
                            "OVERLORD",
                            "Rooms secure. Download the intelligence from the terminal.",
                            4.8,
                            out,
                        );
                    }
                }
            }
            MissionState::IntelAvailable => {
                // Gather Intel hold/stay timer: tap/stand at the terminal, then
                // remain inside the interaction radius until the 5.5s bar fills.
                // Leaving the radius cancels and resets the download.
                let _ = interact_pressed;
                if self.can_interact_intel(player_pos) {
                    self.intel_progress = (self.intel_progress + real_dt / INTEL_GATHER_SECS).clamp(0.0, 1.0);
                    if self.intel_progress >= 1.0 {
                        self.intel_progress = 1.0;
                        if self.try_transition(MissionState::IntelSecured) {
                            self.push_radio(
                                "OVERLORD",
                                "Intel secured. Push out the back exit to extraction!",
                                5.0,
                                out,
                            );
                            self.checkpoint_toast_timer = 2.6;
                            out.push(MissionEvent::CheckpointSaved(4));
                        }
                    }
                } else {
                    self.intel_progress = 0.0;
                }
            }
            MissionState::IntelSecured => {
                if player_pos.z < ZONE_3_MAX_Z + 0.8 {
                    if self.try_transition(MissionState::ExtractionActive) {
                        self.current_zone = 4;
                        self.zone_banner_timer = 3.0;
                        self.extraction_progress = 0.0;
                        out.push(MissionEvent::ZoneBanner(4));
                        self.push_radio(
                            "OVERLORD",
                            "Extraction is active. Move to the marked location.",
                            5.2,
                            out,
                        );
                        if !self.zone4_spawned {
                            self.zone4_spawned = true;
                            out.push(MissionEvent::SpawnZoneEnemies(4));
                        }
                    }
                }
            }
            MissionState::ExtractionActive => {
                // Extraction hold/stay timer: remain on the flare for 4.0s.
                if player_pos.xz_dist(self.extraction_pos) <= EXTRACTION_RADIUS {
                    self.extraction_progress = (self.extraction_progress + real_dt / EXTRACTION_HOLD_SECS).clamp(0.0, 1.0);
                    if self.extraction_progress >= 1.0 {
                        if self.try_transition(MissionState::MissionComplete) {
                            self.time_scale = 1.0;
                            self.push_radio(
                                "OVERLORD",
                                "Vanguard extracted. Outstanding work.",
                                4.0,
                                out,
                            );
                            out.push(MissionEvent::MissionCompleted);
                        }
                    }
                } else {
                    self.extraction_progress = 0.0;
                }
            }
        }
    }
}
