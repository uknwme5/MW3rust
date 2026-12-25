//! Connected 4-zone campaign map for **OPERATION BROKEN IRON**:
//!   Zone 1 — Insertion Alley   (z: +30..+56)
//!   Zone 2 — Market Courtyard  (z: +2..+30) with elevated observation deck & flanking alley
//!   Zone 3 — Safehouse Breach  (z: -22..+2) multi-room interior, breachable door, intel terminal
//!   Zone 4 — Extraction Point  (z: -50..-22) destroyed street, ambush cover, green smoke flare

use crate::math::{clamp, Aabb, Vec3};

pub const MAP_HALF_X: f32 = 22.0;
pub const MAP_MIN_Z: f32 = -50.0;
pub const MAP_MAX_Z: f32 = 56.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Concrete,
    Brick,
    Wood,
    Door,
    BreachPanel,
    Metal,
    Ground,
    Asphalt,
    Plaster,
    Sandbag,
    RustedMetal,
    Fabric,
}

impl Material {
    /// Whether bullets can penetrate this material with reduced damage.
    #[inline]
    pub fn penetrable(self) -> bool {
        matches!(
            self,
            Self::Wood | Self::Door | Self::BreachPanel | Self::Plaster
        )
    }

    /// Damage multiplier retained after passing through this material.
    #[inline]
    pub fn penetration_factor(self) -> f32 {
        match self {
            Self::Wood => 0.56,
            Self::Door => 0.66,
            Self::BreachPanel => 0.52,
            Self::Plaster => 0.48,
            _ => 0.0,
        }
    }

    /// Texture ID bound by the renderer (`crate::textures::TEX_COUNT = 12`).
    #[inline]
    pub fn tex_id(self) -> u8 {
        match self {
            Self::Concrete => 0,
            Self::Brick => 1,
            Self::Wood => 2,
            Self::Door => 3,
            Self::BreachPanel => 4,
            Self::Ground => 5,
            Self::Metal => 6,
            Self::Asphalt => 7,
            Self::Plaster => 8,
            Self::Sandbag => 9,
            Self::RustedMetal => 10,
            Self::Fabric => 11,
        }
    }

    /// Whether explosions destroy this block type.
    #[inline]
    pub fn destructible_by_blast(self) -> bool {
        matches!(self, Self::Door | Self::BreachPanel)
    }

    #[inline]
    pub fn is_wood_footstep(self) -> bool {
        matches!(self, Self::Wood | Self::Door)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    ArmoredTruck,
    BurntCar,
    OilDrumRed,
    OilDrumOlive,
    IntelTerminal,
    ExtractionFlare,
    TacticalLight,
    Table,
    RubblePile,
    SandbagWall,
    AmmoCrate,
}

#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    pub pos: Vec3,
    pub yaw: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub id: u32,
    pub bounds: Aabb,
    pub mat: Material,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub tint: [f32; 3],
    pub uv_scale: f32,
    pub is_breach_gate: bool,
}

impl Block {
    #[inline]
    pub fn is_dynamic(&self) -> bool {
        matches!(self.mat, Material::Door | Material::BreachPanel)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub block_index: usize,
    pub t: f32,
    pub point: Vec3,
    pub normal: Vec3,
    pub mat: Material,
}

pub struct Map {
    pub blocks: Vec<Block>,
    pub props: Vec<Prop>,
    pub tactical_lights: Vec<(Vec3, [f32; 3], f32)>,
    pub spawn_player: Vec3,
    pub spawn_player_yaw: f32,
    pub zone_spawns: [Vec<Vec3>; 4],
    pub patrol_points: [Vec<Vec3>; 4],
    pub cover_points: [Vec<Vec3>; 4],
    pub breach_door_index: usize,
    pub breach_door_pos: Vec3,
    pub courtyard_gate_pos: Vec3,
    pub intel_pos: Vec3,
    pub north_exit_pos: Vec3,
    pub extraction_pos: Vec3,
    pub geometry_version: u32,
    next_id: u32,
}

impl Map {
    /// Build the full 4-zone **OPERATION BROKEN IRON** campaign map.
    pub fn build_campaign() -> Self {
        let mut m = Self {
            blocks: Vec::with_capacity(220),
            props: Vec::with_capacity(48),
            tactical_lights: Vec::new(),
            spawn_player: Vec3::new(0.0, 0.0, 51.0),
            spawn_player_yaw: 0.0, // looking north (-Z)
            zone_spawns: [
                // Zone 1: Insertion Alley patrol
                vec![
                    Vec3::new(-4.8, 0.0, 39.5),
                    Vec3::new(4.8, 0.0, 38.0),
                    Vec3::new(0.0, 0.0, 34.5),
                    Vec3::new(-6.2, 0.0, 34.0),
                ],
                // Zone 2: Market Courtyard + flanking alley + observation deck
                vec![
                    Vec3::new(-9.0, 0.0, 23.0),
                    Vec3::new(6.0, 0.0, 20.5),
                    Vec3::new(-4.0, 0.0, 12.5),
                    Vec3::new(15.5, 0.0, 17.5), // flanking alley guard
                    Vec3::new(-12.5, 2.2, 16.0), // elevated observation deck
                    Vec3::new(5.5, 0.0, 9.0),
                ],
                // Zone 3: Safehouse Interior
                vec![
                    Vec3::new(-4.5, 0.0, -3.5),
                    Vec3::new(4.8, 0.0, -4.5),
                    Vec3::new(-5.2, 0.0, -14.5),
                    Vec3::new(4.5, 0.0, -15.5),
                    Vec3::new(0.2, 0.0, -10.5),
                ],
                // Zone 4: Extraction Ambush
                vec![
                    Vec3::new(-7.5, 0.0, -29.0),
                    Vec3::new(7.5, 0.0, -30.5),
                    Vec3::new(-5.2, 0.0, -36.5),
                    Vec3::new(6.0, 0.0, -38.5),
                    Vec3::new(0.0, 0.0, -34.0),
                ],
            ],
            patrol_points: [
                vec![
                    Vec3::new(-5.0, 0.0, 41.0),
                    Vec3::new(5.0, 0.0, 40.0),
                    Vec3::new(-3.0, 0.0, 34.5),
                    Vec3::new(4.0, 0.0, 34.0),
                ],
                vec![
                    Vec3::new(-8.0, 0.0, 24.0),
                    Vec3::new(7.0, 0.0, 22.0),
                    Vec3::new(-6.0, 0.0, 14.0),
                    Vec3::new(6.0, 0.0, 12.0),
                    Vec3::new(15.5, 0.0, 22.0),
                    Vec3::new(15.5, 0.0, 10.0),
                ],
                vec![
                    Vec3::new(-4.5, 0.0, -4.0),
                    Vec3::new(4.5, 0.0, -4.0),
                    Vec3::new(-5.0, 0.0, -15.0),
                    Vec3::new(5.0, 0.0, -15.0),
                ],
                vec![
                    Vec3::new(-7.0, 0.0, -29.5),
                    Vec3::new(7.0, 0.0, -30.0),
                    Vec3::new(-5.0, 0.0, -37.5),
                    Vec3::new(5.5, 0.0, -38.0),
                ],
            ],
            cover_points: [
                vec![
                    Vec3::new(-5.2, 0.0, 42.5),
                    Vec3::new(5.2, 0.0, 41.0),
                    Vec3::new(-2.8, 0.0, 36.2),
                    Vec3::new(2.8, 0.0, 35.8),
                ],
                vec![
                    Vec3::new(-7.5, 0.0, 21.5),
                    Vec3::new(5.8, 0.0, 18.0),
                    Vec3::new(-5.0, 0.0, 11.2),
                    Vec3::new(6.2, 0.0, 8.2),
                    Vec3::new(15.0, 0.0, 16.0),
                ],
                vec![
                    Vec3::new(-5.2, 0.0, -6.5),
                    Vec3::new(5.2, 0.0, -6.5),
                    Vec3::new(-4.2, 0.0, -15.5),
                    Vec3::new(4.2, 0.0, -15.5),
                ],
                vec![
                    Vec3::new(-7.2, 0.0, -28.0),
                    Vec3::new(7.2, 0.0, -29.0),
                    Vec3::new(-4.8, 0.0, -36.5),
                    Vec3::new(4.8, 0.0, -37.0),
                ],
            ],
            breach_door_index: 0,
            breach_door_pos: Vec3::new(0.0, 1.2, 2.0),
            courtyard_gate_pos: Vec3::new(0.0, 1.2, 30.0),
            intel_pos: Vec3::new(0.0, 1.0, -14.5),
            north_exit_pos: Vec3::new(0.0, 1.2, -22.0),
            extraction_pos: Vec3::new(0.0, 0.5, -44.0),
            geometry_version: 1,
            next_id: 1,
        };

        let conc = [0.88, 0.88, 0.86];
        let brick_a = [0.86, 0.80, 0.74];
        let brick_b = [0.76, 0.72, 0.68];
        let plaster = [0.90, 0.88, 0.84];
        let rust = [0.82, 0.74, 0.68];

        // ===================================================================
        // OUTER PERIMETER BOUNDARIES (all 4 zones enclosed seamlessly)
        // ===================================================================
        m.add_box(Vec3::new(-22.0, 0.0, 55.2), Vec3::new(22.0, 5.2, 56.0), Material::Concrete, conc, 0.35);
        m.add_box(Vec3::new(-22.0, 0.0, -50.0), Vec3::new(22.0, 5.2, -49.2), Material::Concrete, conc, 0.35);
        m.add_box(Vec3::new(-22.0, 0.0, -50.0), Vec3::new(-21.2, 5.5, 56.0), Material::Brick, brick_b, 0.32);
        m.add_box(Vec3::new(21.2, 0.0, -50.0), Vec3::new(22.0, 5.5, 56.0), Material::Brick, brick_b, 0.32);

        // ===================================================================
        // ZONE 1 — INSERTION ALLEY (z: +30..+55.2, narrow urban canyon x: -10..+10)
        // ===================================================================
        // Tall ruined flanking apartment blocks framing the insertion street
        m.add_box(Vec3::new(-21.2, 0.0, 30.2), Vec3::new(-10.0, 9.5, 55.2), Material::Brick, brick_a, 0.25);
        m.add_box(Vec3::new(10.0, 0.0, 30.2), Vec3::new(21.2, 8.8, 55.2), Material::Brick, brick_b, 0.25);
        // Upper cornices/parapets for richer urban silhouette
        m.add_box(Vec3::new(-10.4, 9.5, 30.2), Vec3::new(-9.6, 10.2, 55.2), Material::Concrete, conc, 0.5);
        m.add_box(Vec3::new(9.6, 8.8, 30.2), Vec3::new(10.4, 9.5, 55.2), Material::Concrete, conc, 0.5);

        // Road surface slab overlay (damp asphalt strip down the center)
        m.add_ground_strip(-8.5, 8.5, 30.0, 55.0, Material::Asphalt);

        // Armored military truck collision hull (player starts behind it at z=51)
        m.add_box(Vec3::new(-1.8, 0.0, 46.2), Vec3::new(1.8, 2.15, 49.4), Material::RustedMetal, [0.55, 0.58, 0.48], 0.5);
        m.props.push(Prop { kind: PropKind::ArmoredTruck, pos: Vec3::new(0.0, 0.0, 47.8), yaw: 0.0, scale: 1.0 });

        // Concrete Jersey barriers & patrol outpost cover
        m.add_box(Vec3::new(-6.8, 0.0, 43.2), Vec3::new(-3.2, 1.12, 43.9), Material::Concrete, conc, 0.7);
        m.add_box(Vec3::new(3.2, 0.0, 42.0), Vec3::new(6.8, 1.12, 42.7), Material::Concrete, conc, 0.7);
        m.add_box(Vec3::new(-1.8, 0.0, 38.2), Vec3::new(1.8, 1.08, 38.9), Material::Concrete, conc, 0.7);
        // Sandbag patrol outpost on right
        m.add_box(Vec3::new(4.2, 0.0, 34.8), Vec3::new(7.4, 1.05, 35.6), Material::Sandbag, [0.95, 0.90, 0.80], 0.65);
        m.props.push(Prop { kind: PropKind::SandbagWall, pos: Vec3::new(5.8, 0.0, 35.2), yaw: 0.0, scale: 1.0 });
        // Wooden crates (penetrable cover)
        m.add_wood_crate(Vec3::new(-7.6, 0.0, 36.2), Vec3::new(1.4, 1.2, 1.4));
        m.add_wood_crate(Vec3::new(-7.4, 1.2, 36.3), Vec3::new(0.9, 0.85, 0.9));
        m.add_wood_crate(Vec3::new(7.2, 0.0, 44.5), Vec3::new(1.5, 1.15, 1.5));
        // Oil drums & rubble
        m.add_box(Vec3::new(-8.6, 0.0, 48.0), Vec3::new(-7.9, 1.0, 48.7), Material::Metal, [0.76, 0.34, 0.24], 1.0);
        m.props.push(Prop { kind: PropKind::OilDrumRed, pos: Vec3::new(-8.25, 0.0, 48.35), yaw: 0.0, scale: 1.0 });
        m.props.push(Prop { kind: PropKind::OilDrumOlive, pos: Vec3::new(8.2, 0.0, 37.8), yaw: 0.0, scale: 1.0 });
        m.props.push(Prop { kind: PropKind::RubblePile, pos: Vec3::new(-8.5, 0.0, 40.5), yaw: 0.4, scale: 1.1 });
        m.props.push(Prop { kind: PropKind::AmmoCrate, pos: Vec3::new(-3.2, 0.0, 49.0), yaw: 0.35, scale: 1.0 });

        // Gate framing archway separating Zone 1 and Zone 2 (wide central passage x: -5.5..+5.5)
        m.add_box(Vec3::new(-10.0, 0.0, 29.4), Vec3::new(-5.5, 4.4, 30.2), Material::Concrete, conc, 0.45);
        m.add_box(Vec3::new(5.5, 0.0, 29.4), Vec3::new(10.0, 4.4, 30.2), Material::Concrete, conc, 0.45);
        m.add_box(Vec3::new(-5.5, 3.8, 29.4), Vec3::new(5.5, 4.7, 30.2), Material::Concrete, [0.72, 0.72, 0.70], 0.45);

        // ===================================================================
        // ZONE 2 — MARKET COURTYARD (z: +2..+29.4)
        // Wide bombed street, burnt hulls, sandbags, shattered crates,
        // elevated observation deck (west), real flanking alley (east)!
        // ===================================================================
        m.add_ground_strip(-8.0, 8.0, 2.0, 29.5, Material::Asphalt);

        // West ruined building wall backing the elevated observation deck
        m.add_box(Vec3::new(-21.2, 0.0, 2.5), Vec3::new(-15.5, 8.2, 29.4), Material::Brick, brick_b, 0.28);
        // Elevated observation platform (y = 2.2) at west courtyard edge with real navigable ramp!
        m.add_box(Vec3::new(-15.5, 0.0, 12.0), Vec3::new(-10.8, 2.2, 20.0), Material::Concrete, [0.80, 0.78, 0.74], 0.4);
        // Low parapet cover along observation deck east edge
        m.add_box(Vec3::new(-11.2, 2.2, 12.0), Vec3::new(-10.8, 3.15, 16.5), Material::Sandbag, [0.92, 0.88, 0.78], 0.6);
        // Stepped ramp south side so player & bots can climb up easily (step height <= 0.45m!)
        for s in 0..5 {
            let y_top = (s + 1) as f32 * 0.44;
            let z0 = 20.0 + (4 - s) as f32 * 1.1;
            m.add_box(Vec3::new(-15.0, 0.0, z0), Vec3::new(-11.2, y_top, z0 + 1.1), Material::Concrete, [0.76, 0.74, 0.70], 0.5);
        }

        // Real navigable EAST FLANKING ALLEY (x: +12.5..+19.5, z: +2..+28)
        // Market stall divider wall separates main courtyard from flanking alley, with open north & south entries
        m.add_box(Vec3::new(11.6, 0.0, 6.2), Vec3::new(12.5, 3.6, 25.2), Material::Brick, brick_a, 0.4);
        // Breachable shortcut panel in the flanking alley wall!
        m.add_breach_panel(Vec3::new(11.62, 0.0, 14.2), Vec3::new(12.48, 2.45, 16.8), false);
        // Cut doorway framing? Keep wall split cleanly around breach panel by adding piers instead:
        // Replace solid divider approach: actually let's remove the overlapping center by not putting brick over 14.2..16.8.
        m.blocks.pop(); // remove breach panel temporarily
        m.blocks.pop(); // remove solid wall
        m.add_box(Vec3::new(11.6, 0.0, 6.2), Vec3::new(12.5, 3.6, 14.2), Material::Brick, brick_a, 0.4);
        m.add_breach_panel(Vec3::new(11.65, 0.0, 14.2), Vec3::new(12.45, 2.45, 16.8), false);
        m.add_box(Vec3::new(11.6, 2.45, 14.2), Vec3::new(12.5, 3.6, 16.8), Material::Brick, brick_a, 0.4);
        m.add_box(Vec3::new(11.6, 0.0, 16.8), Vec3::new(12.5, 3.6, 25.2), Material::Brick, brick_a, 0.4);
        // Flanking alley crate cover
        m.add_wood_crate(Vec3::new(15.2, 0.0, 19.5), Vec3::new(1.5, 1.15, 1.5));
        m.add_box(Vec3::new(14.5, 0.0, 11.2), Vec3::new(17.5, 1.1, 11.9), Material::Concrete, conc, 0.65);

        // Burnt vehicle hulls in courtyard (real collision + detailed car prop)
        m.add_box(Vec3::new(-4.8, 0.0, 21.0), Vec3::new(-1.0, 1.45, 23.2), Material::RustedMetal, rust, 0.55);
        m.props.push(Prop { kind: PropKind::BurntCar, pos: Vec3::new(-2.9, 0.0, 22.1), yaw: 0.25, scale: 1.0 });
        m.add_box(Vec3::new(2.2, 0.0, 13.0), Vec3::new(6.0, 1.45, 15.2), Material::RustedMetal, rust, 0.55);
        m.props.push(Prop { kind: PropKind::BurntCar, pos: Vec3::new(4.1, 0.0, 14.1), yaw: -0.35, scale: 1.0 });

        // Sandbag emplacements & market crates
        m.add_box(Vec3::new(4.8, 0.0, 23.5), Vec3::new(8.2, 1.08, 24.3), Material::Sandbag, [0.95, 0.90, 0.78], 0.6);
        m.add_box(Vec3::new(-7.6, 0.0, 11.0), Vec3::new(-4.2, 1.08, 11.8), Material::Sandbag, [0.95, 0.90, 0.78], 0.6);
        m.add_box(Vec3::new(-1.8, 0.0, 6.2), Vec3::new(1.8, 1.05, 6.9), Material::Concrete, conc, 0.65);
        m.add_wood_crate(Vec3::new(-8.6, 0.0, 16.5), Vec3::new(1.5, 1.25, 1.5));
        m.add_wood_crate(Vec3::new(-8.5, 1.25, 16.6), Vec3::new(1.0, 0.85, 1.0));
        m.add_wood_crate(Vec3::new(7.4, 0.0, 18.2), Vec3::new(1.4, 1.15, 1.4));
        m.add_wood_crate(Vec3::new(-5.8, 0.0, 6.5), Vec3::new(1.5, 1.2, 1.5));
        m.add_wood_crate(Vec3::new(6.8, 0.0, 7.2), Vec3::new(1.4, 1.2, 1.4));
        m.props.push(Prop { kind: PropKind::RubblePile, pos: Vec3::new(-9.0, 0.0, 25.0), yaw: 1.2, scale: 1.3 });
        m.props.push(Prop { kind: PropKind::OilDrumRed, pos: Vec3::new(9.2, 0.0, 20.5), yaw: 0.0, scale: 1.0 });
        m.props.push(Prop { kind: PropKind::AmmoCrate, pos: Vec3::new(9.0, 0.0, 24.0), yaw: -0.4, scale: 1.0 });

        // ===================================================================
        // ZONE 3 — SAFEHOUSE BREACH (z: -22..+2, x: -9..+9)
        // Multi-room interior building with locked wooden breach door,
        // cracked plaster walls, tactical lights, furniture & Intel Terminal!
        // ===================================================================
        let sx = 9.0;
        let sh = 3.8;
        let wt = 0.48;
        let door_h = 2.55;

        // Flanking outer alley seal walls connecting courtyard side walls into safehouse
        m.add_box(Vec3::new(-21.2, 0.0, 1.5), Vec3::new(-sx, 4.4, 2.2), Material::Brick, brick_b, 0.35);
        m.add_box(Vec3::new(sx, 0.0, 1.5), Vec3::new(21.2, 4.4, 2.2), Material::Brick, brick_b, 0.35);
        // Side seal walls beside safehouse
        m.add_box(Vec3::new(-21.2, 0.0, -22.2), Vec3::new(-sx, 4.4, 1.5), Material::Brick, brick_b, 0.3);
        m.add_box(Vec3::new(sx, 0.0, -22.2), Vec3::new(21.2, 4.4, 1.5), Material::Brick, brick_b, 0.3);

        // Safehouse SOUTH FACADE (z = +2.0) with LOCKED BREACHABLE ENTRANCE
        m.add_box(Vec3::new(-sx, 0.0, 1.52), Vec3::new(-5.8, sh, 2.0), Material::Plaster, plaster, 0.42);
        // Left cracked plaster window opening (-5.8..-3.4)
        m.add_box(Vec3::new(-5.8, 0.0, 1.52), Vec3::new(-3.4, 1.05, 2.0), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(-5.8, 2.45, 1.52), Vec3::new(-3.4, sh, 2.0), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(-3.4, 0.0, 1.52), Vec3::new(-1.25, sh, 2.0), Material::Plaster, plaster, 0.42);
        // MAIN BREACH DOOR (-1.25..1.25) — destroyed by breach charge OR RPG/Frag!
        m.breach_door_index = m.add_breach_panel(
            Vec3::new(-1.23, 0.0, 1.66),
            Vec3::new(1.23, door_h, 1.90),
            true,
        );
        m.add_box(Vec3::new(-1.25, door_h, 1.52), Vec3::new(1.25, sh, 2.0), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(1.25, 0.0, 1.52), Vec3::new(3.5, sh, 2.0), Material::Plaster, plaster, 0.42);
        // Right side breach panel (3.5..5.9)
        m.add_breach_panel(Vec3::new(3.5, 0.0, 1.66), Vec3::new(5.9, door_h, 1.90), false);
        m.add_box(Vec3::new(3.5, door_h, 1.52), Vec3::new(5.9, sh, 2.0), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(5.9, 0.0, 1.52), Vec3::new(sx, sh, 2.0), Material::Plaster, plaster, 0.42);

        // Safehouse NORTH FACADE (z = -22.0) — exit to Zone 4 Extraction!
        m.add_box(Vec3::new(-sx, 0.0, -22.0), Vec3::new(-1.4, sh, -22.0 + wt), Material::Plaster, plaster, 0.42);
        // Open back exit doorway (with destructible wooden door)
        m.add_door(Vec3::new(-1.38, 0.0, -21.84), Vec3::new(1.38, door_h, -21.68));
        m.add_box(Vec3::new(-1.4, door_h, -22.0), Vec3::new(1.4, sh, -22.0 + wt), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(1.4, 0.0, -22.0), Vec3::new(sx, sh, -22.0 + wt), Material::Plaster, plaster, 0.42);

        // Safehouse WEST & EAST exterior walls
        m.add_box(Vec3::new(-sx, 0.0, -22.0), Vec3::new(-sx + wt, sh, 2.0), Material::Plaster, plaster, 0.42);
        m.add_box(Vec3::new(sx - wt, 0.0, -22.0), Vec3::new(sx, sh, 2.0), Material::Plaster, plaster, 0.42);

        // Roof slab covering safehouse interior
        m.add_box(Vec3::new(-sx - 0.3, sh, -22.3), Vec3::new(sx + 0.3, sh + 0.38, 2.3), Material::Concrete, [0.58, 0.56, 0.54], 0.35);

        // Interior room divider wall along z = -9.5 (splits Entry Hall from Intel Command Room)
        m.add_box(Vec3::new(-sx + wt, 0.0, -9.7), Vec3::new(-2.2, sh, -9.3), Material::Plaster, [0.84, 0.80, 0.75], 0.5);
        m.add_box(Vec3::new(2.2, 0.0, -9.7), Vec3::new(sx - wt, sh, -9.3), Material::Plaster, [0.84, 0.80, 0.75], 0.5);
        // Header over central command doorway
        m.add_box(Vec3::new(-2.2, door_h, -9.7), Vec3::new(2.2, sh, -9.3), Material::Plaster, [0.84, 0.80, 0.75], 0.5);
        // Interior side partition walls creating flanking cover
        m.add_box(Vec3::new(-3.8, 0.0, -5.8), Vec3::new(-3.4, 2.1, -1.6), Material::Wood, [0.90, 0.84, 0.74], 0.6);
        m.add_box(Vec3::new(3.4, 0.0, -6.2), Vec3::new(3.8, 2.1, -2.0), Material::Wood, [0.90, 0.84, 0.74], 0.6);

        // Furniture & tactical interior cover
        m.add_box(Vec3::new(-6.6, 0.0, -4.8), Vec3::new(-5.0, 0.85, -3.6), Material::Wood, [0.82, 0.70, 0.55], 0.8);
        m.props.push(Prop { kind: PropKind::Table, pos: Vec3::new(-5.8, 0.0, -4.2), yaw: 0.0, scale: 1.0 });
        m.add_box(Vec3::new(5.2, 0.0, -14.2), Vec3::new(7.4, 0.85, -12.8), Material::Wood, [0.82, 0.70, 0.55], 0.8);
        m.props.push(Prop { kind: PropKind::Table, pos: Vec3::new(6.3, 0.0, -13.5), yaw: 0.0, scale: 1.0 });
        m.add_wood_crate(Vec3::new(-6.5, 0.0, -16.8), Vec3::new(1.6, 1.15, 1.4));
        m.add_wood_crate(Vec3::new(4.8, 0.0, -18.5), Vec3::new(1.5, 1.1, 1.5));

        // Intel Terminal desk (center of north room at (0, 0, -14.5))
        m.add_box(Vec3::new(-1.1, 0.0, -15.2), Vec3::new(1.1, 0.92, -13.8), Material::Metal, [0.42, 0.46, 0.48], 0.7);
        m.props.push(Prop { kind: PropKind::IntelTerminal, pos: Vec3::new(0.0, 0.92, -14.5), yaw: 0.0, scale: 1.0 });

        // Interior tactical lights (warm amber & cool cyan glow)
        m.tactical_lights.push((Vec3::new(0.0, 3.25, -4.0), [1.0, 0.80, 0.46], 3.8));
        m.tactical_lights.push((Vec3::new(0.0, 3.25, -14.5), [0.35, 0.86, 1.0], 4.2));
        m.props.push(Prop { kind: PropKind::TacticalLight, pos: Vec3::new(0.0, 3.65, -4.0), yaw: 0.0, scale: 1.0 });
        m.props.push(Prop { kind: PropKind::TacticalLight, pos: Vec3::new(0.0, 3.65, -14.5), yaw: 0.0, scale: 1.0 });
        m.props.push(Prop { kind: PropKind::AmmoCrate, pos: Vec3::new(-7.2, 0.0, -6.8), yaw: 0.2, scale: 1.0 });

        // ===================================================================
        // ZONE 4 — EXTRACTION POINT (z: -49.2..-22.0)
        // Destroyed urban street, ambush cover, smoke & green extraction flare
        // ===================================================================
        m.add_ground_strip(-9.0, 9.0, -49.0, -22.0, Material::Asphalt);
        // Ruined side silhouettes
        m.add_box(Vec3::new(-21.2, 0.0, -49.2), Vec3::new(-12.5, 7.6, -22.2), Material::Brick, brick_a, 0.28);
        m.add_box(Vec3::new(12.5, 0.0, -49.2), Vec3::new(21.2, 7.2, -22.2), Material::Brick, brick_b, 0.28);

        // Ambush cover barriers
        m.add_box(Vec3::new(-6.8, 0.0, -27.2), Vec3::new(-3.2, 1.15, -26.5), Material::Concrete, conc, 0.65);
        m.add_box(Vec3::new(3.2, 0.0, -28.0), Vec3::new(6.8, 1.15, -27.3), Material::Concrete, conc, 0.65);
        m.add_box(Vec3::new(-2.0, 0.0, -32.8), Vec3::new(2.0, 1.10, -32.0), Material::Sandbag, [0.94, 0.88, 0.78], 0.6);
        m.add_box(Vec3::new(-8.6, 0.0, -36.5), Vec3::new(-4.8, 1.45, -34.3), Material::RustedMetal, rust, 0.55);
        m.props.push(Prop { kind: PropKind::BurntCar, pos: Vec3::new(-6.7, 0.0, -35.4), yaw: 0.42, scale: 1.0 });
        m.add_wood_crate(Vec3::new(5.6, 0.0, -36.5), Vec3::new(1.5, 1.2, 1.5));
        m.add_box(Vec3::new(-4.8, 0.0, -41.5), Vec3::new(-1.8, 1.05, -40.8), Material::Concrete, conc, 0.65);
        m.add_box(Vec3::new(1.8, 0.0, -41.5), Vec3::new(4.8, 1.05, -40.8), Material::Concrete, conc, 0.65);

        // Extraction zone green smoke flare prop + light
        m.props.push(Prop { kind: PropKind::ExtractionFlare, pos: Vec3::new(0.0, 0.0, -44.0), yaw: 0.0, scale: 1.0 });
        m.tactical_lights.push((Vec3::new(0.0, 1.0, -44.0), [0.22, 1.0, 0.42], 5.5));
        m.props.push(Prop { kind: PropKind::RubblePile, pos: Vec3::new(8.8, 0.0, -31.5), yaw: 0.6, scale: 1.2 });
        m.props.push(Prop { kind: PropKind::AmmoCrate, pos: Vec3::new(7.6, 0.0, -42.5), yaw: 0.6, scale: 1.0 });

        m
    }

    fn add_ground_strip(&mut self, x0: f32, x1: f32, z0: f32, z1: f32, mat: Material) {
        self.add_box(
            Vec3::new(x0, -0.08, z0),
            Vec3::new(x1, 0.015, z1),
            mat,
            [0.95, 0.96, 0.98],
            0.22,
        );
    }

    fn add_box(&mut self, min: Vec3, max: Vec3, mat: Material, tint: [f32; 3], uv_scale: f32) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let idx = self.blocks.len();
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat,
            hp: f32::INFINITY,
            max_hp: f32::INFINITY,
            alive: true,
            tint,
            uv_scale,
            is_breach_gate: false,
        });
        idx
    }

    fn add_wood_crate(&mut self, min: Vec3, size: Vec3) {
        self.add_box(min, min + size, Material::Wood, [0.95, 0.88, 0.78], 0.82);
    }

    fn add_door(&mut self, min: Vec3, max: Vec3) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let idx = self.blocks.len();
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat: Material::Door,
            hp: 75.0,
            max_hp: 75.0,
            alive: true,
            tint: [0.95, 0.86, 0.76],
            uv_scale: 0.55,
            is_breach_gate: false,
        });
        idx
    }

    fn add_breach_panel(&mut self, min: Vec3, max: Vec3, is_breach_gate: bool) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let idx = self.blocks.len();
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat: Material::BreachPanel,
            hp: 160.0,
            max_hp: 160.0,
            alive: true,
            tint: [1.0, 0.96, 0.90],
            uv_scale: 0.45,
            is_breach_gate,
        });
        idx
    }

    pub fn is_breach_door_alive(&self) -> bool {
        self.blocks
            .get(self.breach_door_index)
            .map(|b| b.alive)
            .unwrap_or(false)
    }

    /// Force-open the safehouse breach door (changes real geometry & collision state!).
    pub fn force_breach_door(&mut self) -> Option<(Vec3, Vec3, Material)> {
        let b = self.blocks.get_mut(self.breach_door_index)?;
        if !b.alive {
            return None;
        }
        b.alive = false;
        b.hp = 0.0;
        self.geometry_version = self.geometry_version.wrapping_add(1);
        Some((b.bounds.center(), b.bounds.size(), b.mat))
    }

    pub fn reset_destructibles(&mut self) {
        let mut changed = false;
        for b in &mut self.blocks {
            if b.is_dynamic() && (!b.alive || b.hp < b.max_hp) {
                b.alive = true;
                b.hp = b.max_hp;
                changed = true;
            }
        }
        if changed {
            self.geometry_version = self.geometry_version.wrapping_add(1);
        }
    }

    pub fn damage_block(&mut self, index: usize, dmg: f32) -> Option<(Vec3, Material, bool)> {
        let b = self.blocks.get_mut(index)?;
        if !b.alive || !b.is_dynamic() {
            return None;
        }
        b.hp -= dmg;
        if b.hp <= 0.0 {
            b.alive = false;
            b.hp = 0.0;
            let c = b.bounds.center();
            let mat = b.mat;
            let gate = b.is_breach_gate;
            self.geometry_version = self.geometry_version.wrapping_add(1);
            return Some((c, mat, gate));
        }
        None
    }

    pub fn blast_destructibles(
        &mut self,
        center: Vec3,
        radius: f32,
    ) -> Vec<(Vec3, Vec3, Material, bool)> {
        let r2 = radius * radius;
        let mut destroyed = Vec::new();
        for b in &mut self.blocks {
            if !b.alive || !b.mat.destructible_by_blast() {
                continue;
            }
            let cx = clamp(center.x, b.bounds.min.x, b.bounds.max.x);
            let cy = clamp(center.y, b.bounds.min.y, b.bounds.max.y);
            let cz = clamp(center.z, b.bounds.min.z, b.bounds.max.z);
            let d2 = (Vec3::new(cx, cy, cz) - center).len_sq();
            if d2 <= r2 {
                b.alive = false;
                b.hp = 0.0;
                destroyed.push((b.bounds.center(), b.bounds.size(), b.mat, b.is_breach_gate));
            }
        }
        if !destroyed.is_empty() {
            self.geometry_version = self.geometry_version.wrapping_add(1);
        }
        destroyed
    }

    pub fn raycast_all(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Vec<RayHit> {
        let mut hits = Vec::with_capacity(8);
        if dir.y < -1e-6 && origin.y >= 0.0 {
            let tg = -origin.y / dir.y;
            if tg >= 0.0 && tg <= max_dist {
                hits.push(RayHit {
                    block_index: usize::MAX,
                    t: tg,
                    point: origin + dir * tg,
                    normal: Vec3::UP,
                    mat: Material::Ground,
                });
            }
        }
        for (i, b) in self.blocks.iter().enumerate() {
            if !b.alive || b.bounds.max.y <= 0.02 {
                continue;
            }
            if let Some((t_enter, _t_exit, normal)) =
                b.bounds.intersect_segment(origin, dir, max_dist)
            {
                if t_enter >= 0.0 && t_enter <= max_dist {
                    hits.push(RayHit {
                        block_index: i,
                        t: t_enter,
                        point: origin + dir * t_enter,
                        normal,
                        mat: b.mat,
                    });
                }
            }
        }
        hits.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        hits
    }

    pub fn raycast_closest(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
        self.raycast_all(origin, dir, max_dist).into_iter().next()
    }

    pub fn has_line_of_sight(&self, a: Vec3, b: Vec3) -> bool {
        let delta = b - a;
        let dist = delta.len();
        if dist < 1e-4 {
            return true;
        }
        let dir = delta * (1.0 / dist);
        for blk in &self.blocks {
            if !blk.alive || blk.bounds.max.y <= 0.05 {
                continue;
            }
            if let Some((t, _, _)) = blk.bounds.intersect_segment(a, dir, dist - 0.05) {
                if t > 0.05 && t < dist - 0.05 {
                    return false;
                }
            }
        }
        true
    }

    pub fn resolve_cylinder(&self, mut pos: Vec3, radius: f32, height: f32) -> (Vec3, bool) {
        let mut grounded = false;
        if pos.y <= 0.0 {
            pos.y = 0.0;
            grounded = true;
        }
        for _ in 0..2 {
            for b in &self.blocks {
                if !b.alive || b.bounds.max.y <= 0.02 {
                    continue;
                }
                if pos.y >= b.bounds.max.y || pos.y + height <= b.bounds.min.y {
                    continue;
                }
                let cx = clamp(pos.x, b.bounds.min.x, b.bounds.max.x);
                let cz = clamp(pos.z, b.bounds.min.z, b.bounds.max.z);
                let dx = pos.x - cx;
                let dz = pos.z - cz;
                let d2 = dx * dx + dz * dz;
                if d2 < radius * radius {
                    if pos.y >= b.bounds.max.y - 0.50 {
                        pos.y = b.bounds.max.y;
                        grounded = true;
                        continue;
                    }
                    if d2 > 1e-7 {
                        let d = d2.sqrt();
                        let push = radius - d;
                        pos.x += (dx / d) * push;
                        pos.z += (dz / d) * push;
                    } else {
                        let dl = (pos.x - b.bounds.min.x).abs();
                        let dr = (b.bounds.max.x - pos.x).abs();
                        let df = (pos.z - b.bounds.min.z).abs();
                        let db = (b.bounds.max.z - pos.z).abs();
                        let m = dl.min(dr).min(df).min(db);
                        if m == dl {
                            pos.x = b.bounds.min.x - radius;
                        } else if m == dr {
                            pos.x = b.bounds.max.x + radius;
                        } else if m == df {
                            pos.z = b.bounds.min.z - radius;
                        } else {
                            pos.z = b.bounds.max.z + radius;
                        }
                    }
                }
            }
        }
        pos.x = clamp(pos.x, -MAP_HALF_X + 1.0, MAP_HALF_X - 1.0);
        pos.z = clamp(pos.z, MAP_MIN_Z + 1.0, MAP_MAX_Z - 1.0);
        (pos, grounded)
    }

    pub fn is_on_wood(&self, pos: Vec3) -> bool {
        for b in &self.blocks {
            if !b.alive || !b.mat.is_wood_footstep() {
                continue;
            }
            if pos.x >= b.bounds.min.x
                && pos.x <= b.bounds.max.x
                && pos.z >= b.bounds.min.z
                && pos.z <= b.bounds.max.z
                && (pos.y - b.bounds.max.y).abs() < 0.25
            {
                return true;
            }
        }
        false
    }

    pub fn alive_doors(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| b.alive && b.mat == Material::Door)
            .count()
    }

    pub fn alive_breach_panels(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| b.alive && b.mat == Material::BreachPanel)
            .count()
    }

    pub fn zone_spawn_point(zone: u8) -> (Vec3, f32) {
        match zone {
            1 => (Vec3::new(0.0, 0.0, 51.0), 0.0),
            2 => (Vec3::new(0.0, 0.0, 27.5), 0.0),
            3 => (Vec3::new(0.0, 0.0, 5.8), 0.0),
            _ => (Vec3::new(0.0, 0.0, -24.5), 0.0),
        }
    }

    /// Safe, already-cleared rear position for the zone that a checkpoint was
    /// saved in. Checkpoints must NEVER respawn the player inside the next
    /// active combat zone or in enemy line of sight.
    ///
    /// `zone` is the checkpoint zone number (2 = after clearing zone 1,
    /// 3 = after clearing zone 2, 4 = after clearing zone 3).
    pub fn checkpoint_rear_pos(zone: u8) -> Vec3 {
        match zone {
            2 => Vec3::new(0.0, 0.0, 56.0),  // rear of Zone 1 insertion alley
            3 => Vec3::new(-6.0, 0.0, 28.0), // rear of Zone 2 market courtyard
            4 => Vec3::new(0.0, 0.0, -9.0),  // behind safehouse exit doorframe, facing Zone 4
            _ => Vec3::new(0.0, 0.0, 51.0),
        }
    }
}
