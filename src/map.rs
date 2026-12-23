//! Compact MW3-inspired urban compound arena: central multi-room house,
//! wooden destructible doors, breachable wall panels, concrete barriers,
//! wooden crates, steel oil drums, and tactical alleyways.

use crate::math::{clamp, Aabb, Vec3};

pub const ARENA_HALF_X: f32 = 20.0;
pub const ARENA_HALF_Z: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Concrete,
    HouseWall,
    Wood,
    Door,
    BreachPanel,
    Metal,
    Ground,
}

impl Material {
    /// Whether bullets can penetrate this material with reduced damage.
    #[inline]
    pub fn penetrable(self) -> bool {
        matches!(self, Self::Wood | Self::Door | Self::BreachPanel)
    }

    /// Damage multiplier retained after passing through this material.
    #[inline]
    pub fn penetration_factor(self) -> f32 {
        match self {
            Self::Wood => 0.55,
            Self::Door => 0.65,
            Self::BreachPanel => 0.52,
            _ => 0.0,
        }
    }

    /// Texture ID bound by the renderer.
    #[inline]
    pub fn tex_id(self) -> u8 {
        match self {
            Self::Concrete => 0,
            Self::HouseWall => 1,
            Self::Wood => 2,
            Self::Door => 3,
            Self::BreachPanel => 4,
            Self::Ground => 5,
            Self::Metal => 6,
        }
    }

    /// Whether explosions destroy this block type.
    #[inline]
    pub fn destructible_by_blast(self) -> bool {
        matches!(self, Self::Door | Self::BreachPanel)
    }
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
    pub spawn_player: Vec3,
    pub spawn_player_yaw: f32,
    pub bot_spawns: Vec<Vec3>,
    pub patrol_points: Vec<Vec3>,
    pub cover_points: Vec<Vec3>,
    /// Incremented whenever a door or breachable panel is destroyed so renderer rebuilds dynamic mesh.
    pub geometry_version: u32,
    next_id: u32,
}

impl Map {
    pub fn build_compound() -> Self {
        let mut m = Self {
            blocks: Vec::with_capacity(96),
            spawn_player: Vec3::new(0.0, 0.0, 14.5),
            spawn_player_yaw: 0.0, // looking north (-Z) toward the central compound house
            bot_spawns: vec![
                Vec3::new(-16.0, 0.0, -14.0),
                Vec3::new(16.0, 0.0, -14.0),
                Vec3::new(-16.5, 0.0, -2.0),
                Vec3::new(16.5, 0.0, -2.0),
                Vec3::new(0.0, 0.0, -14.5),
                Vec3::new(-9.0, 0.0, -14.0),
                Vec3::new(9.0, 0.0, -14.0),
                Vec3::new(-16.0, 0.0, 8.5),
                Vec3::new(16.0, 0.0, 8.5),
            ],
            patrol_points: vec![
                Vec3::new(0.0, 0.0, -12.0),
                Vec3::new(-12.5, 0.0, -10.5),
                Vec3::new(12.5, 0.0, -10.5),
                Vec3::new(-12.5, 0.0, 0.0),
                Vec3::new(12.5, 0.0, 0.0),
                Vec3::new(-12.5, 0.0, 9.5),
                Vec3::new(12.5, 0.0, 9.5),
                Vec3::new(-4.5, 0.0, 2.2),
                Vec3::new(4.5, 0.0, 2.2),
                Vec3::new(-4.5, 0.0, -2.5),
                Vec3::new(4.5, 0.0, -2.5),
                Vec3::new(0.0, 0.0, 9.2),
            ],
            cover_points: vec![
                Vec3::new(-6.0, 0.0, 10.6),
                Vec3::new(6.0, 0.0, 10.6),
                Vec3::new(-13.8, 0.0, -5.0),
                Vec3::new(13.8, 0.0, -5.0),
                Vec3::new(-13.5, 0.0, 4.5),
                Vec3::new(13.5, 0.0, 4.5),
                Vec3::new(-5.5, 0.0, -10.8),
                Vec3::new(5.5, 0.0, -10.8),
                Vec3::new(-2.8, 0.0, -1.8),
                Vec3::new(3.2, 0.0, 1.8),
                Vec3::new(-11.0, 0.0, 12.2),
                Vec3::new(11.0, 0.0, 12.2),
            ],
            geometry_version: 1,
            next_id: 1,
        };

        let wall_h = 4.2;
        let t = 0.6;

        // -------------------------------------------------------------------
        // 1. Perimeter concrete walls enclosing the urban compound
        // -------------------------------------------------------------------
        m.add_box(Vec3::new(-ARENA_HALF_X, 0.0, -ARENA_HALF_Z), Vec3::new(ARENA_HALF_X, wall_h, -ARENA_HALF_Z + t), Material::Concrete, [0.92, 0.90, 0.86], 0.5);
        m.add_box(Vec3::new(-ARENA_HALF_X, 0.0, ARENA_HALF_Z - t), Vec3::new(ARENA_HALF_X, wall_h, ARENA_HALF_Z), Material::Concrete, [0.92, 0.90, 0.86], 0.5);
        m.add_box(Vec3::new(-ARENA_HALF_X, 0.0, -ARENA_HALF_Z), Vec3::new(-ARENA_HALF_X + t, wall_h, ARENA_HALF_Z), Material::Concrete, [0.88, 0.86, 0.82], 0.5);
        m.add_box(Vec3::new(ARENA_HALF_X - t, 0.0, -ARENA_HALF_Z), Vec3::new(ARENA_HALF_X, wall_h, ARENA_HALF_Z), Material::Concrete, [0.88, 0.86, 0.82], 0.5);

        // Perimeter top trim caps
        m.add_box(Vec3::new(-ARENA_HALF_X, wall_h, -ARENA_HALF_Z), Vec3::new(ARENA_HALF_X, wall_h + 0.25, -ARENA_HALF_Z + t + 0.12), Material::Metal, [0.55, 0.57, 0.54], 0.5);
        m.add_box(Vec3::new(-ARENA_HALF_X, wall_h, ARENA_HALF_Z - t - 0.12), Vec3::new(ARENA_HALF_X, wall_h + 0.25, ARENA_HALF_Z), Material::Metal, [0.55, 0.57, 0.54], 0.5);

        // -------------------------------------------------------------------
        // 2. Central multi-room tactical house: X in [-8, 8], Z in [-6, 6]
        // -------------------------------------------------------------------
        let hx = 8.0;
        let hz = 6.0;
        let wt = 0.45; // exterior wall thickness
        let h = 3.5; // ceiling height
        let door_h = 2.35;
        let house_tint = [0.96, 0.91, 0.82];
        let interior_tint = [0.88, 0.84, 0.76];

        // --- South facade (Z = +6, facing player spawn) ---
        // Left solid pier (-8..-5.8)
        m.add_box(Vec3::new(-hx, 0.0, hz - wt), Vec3::new(-5.8, h, hz), Material::HouseWall, house_tint, 0.45);
        // Breachable wall panel (-5.8..-3.4) -> opens directly into SW Entry Room!
        m.add_breach_panel(Vec3::new(-5.8, 0.0, hz - wt + 0.06), Vec3::new(-3.4, 2.55, hz - 0.06));
        m.add_box(Vec3::new(-5.8, 2.55, hz - wt), Vec3::new(-3.4, h, hz), Material::HouseWall, house_tint, 0.45);
        // Pier (-3.4..-1.1)
        m.add_box(Vec3::new(-3.4, 0.0, hz - wt), Vec3::new(-1.1, h, hz), Material::HouseWall, house_tint, 0.45);
        // Main Front Doorway (-1.1..1.1) + Destructible wooden double-width door
        m.add_door(Vec3::new(-1.08, 0.0, hz - wt * 0.5 - 0.07), Vec3::new(1.08, door_h, hz - wt * 0.5 + 0.07));
        m.add_box(Vec3::new(-1.1, door_h, hz - wt), Vec3::new(1.1, h, hz), Material::HouseWall, house_tint, 0.45);
        // Pier (1.1..3.5)
        m.add_box(Vec3::new(1.1, 0.0, hz - wt), Vec3::new(3.5, h, hz), Material::HouseWall, house_tint, 0.45);
        // Window opening (3.5..6.0, sill 0.95..2.35)
        m.add_box(Vec3::new(3.5, 0.0, hz - wt), Vec3::new(6.0, 0.95, hz), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(3.5, 2.35, hz - wt), Vec3::new(6.0, h, hz), Material::HouseWall, house_tint, 0.45);
        // Right pier (6.0..8.0)
        m.add_box(Vec3::new(6.0, 0.0, hz - wt), Vec3::new(hx, h, hz), Material::HouseWall, house_tint, 0.45);

        // --- North facade (Z = -6) ---
        m.add_box(Vec3::new(-hx, 0.0, -hz), Vec3::new(-5.5, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        // North-west window (-5.5..-3.0)
        m.add_box(Vec3::new(-5.5, 0.0, -hz), Vec3::new(-3.0, 0.95, -hz + wt), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(-5.5, 2.35, -hz), Vec3::new(-3.0, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(-3.0, 0.0, -hz), Vec3::new(-1.05, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        // North back door (-1.05..1.05)
        m.add_door(Vec3::new(-1.03, 0.0, -hz + wt * 0.5 - 0.07), Vec3::new(1.03, door_h, -hz + wt * 0.5 + 0.07));
        m.add_box(Vec3::new(-1.05, door_h, -hz), Vec3::new(1.05, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(1.05, 0.0, -hz), Vec3::new(3.6, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        // North-east Breachable Wall Panel (3.6..6.0)
        m.add_breach_panel(Vec3::new(3.6, 0.0, -hz + 0.06), Vec3::new(6.0, 2.55, -hz + wt - 0.06));
        m.add_box(Vec3::new(3.6, 2.55, -hz), Vec3::new(6.0, h, -hz + wt), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(6.0, 0.0, -hz), Vec3::new(hx, h, -hz + wt), Material::HouseWall, house_tint, 0.45);

        // --- West facade (X = -8) ---
        m.add_box(Vec3::new(-hx, 0.0, -hz + wt), Vec3::new(-hx + wt, h, -1.5), Material::HouseWall, house_tint, 0.45);
        // West side breachable doorway (-1.5..0.9)
        m.add_door(Vec3::new(-hx + wt * 0.5 - 0.07, 0.0, -1.48), Vec3::new(-hx + wt * 0.5 + 0.07, door_h, 0.88));
        m.add_box(Vec3::new(-hx, door_h, -1.5), Vec3::new(-hx + wt, h, 0.9), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(-hx, 0.0, 0.9), Vec3::new(-hx + wt, h, hz - wt), Material::HouseWall, house_tint, 0.45);

        // --- East facade (X = +8) ---
        m.add_box(Vec3::new(hx - wt, 0.0, -hz + wt), Vec3::new(hx, h, -3.2), Material::HouseWall, house_tint, 0.45);
        // East breachable wall panel (-3.2..-0.8)
        m.add_breach_panel(Vec3::new(hx - wt + 0.06, 0.0, -3.2), Vec3::new(hx - 0.06, 2.55, -0.8));
        m.add_box(Vec3::new(hx - wt, 2.55, -3.2), Vec3::new(hx, h, -0.8), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(hx - wt, 0.0, -0.8), Vec3::new(hx, h, 1.4), Material::HouseWall, house_tint, 0.45);
        // East side door (1.4..3.5)
        m.add_door(Vec3::new(hx - wt * 0.5 - 0.07, 0.0, 1.42), Vec3::new(hx - wt * 0.5 + 0.07, door_h, 3.48));
        m.add_box(Vec3::new(hx - wt, door_h, 1.4), Vec3::new(hx, h, 3.5), Material::HouseWall, house_tint, 0.45);
        m.add_box(Vec3::new(hx - wt, 0.0, 3.5), Vec3::new(hx, h, hz - wt), Material::HouseWall, house_tint, 0.45);

        // --- Roof slab with parapet lips ---
        m.add_box(Vec3::new(-hx - 0.25, h, -hz - 0.25), Vec3::new(hx + 0.25, h + 0.35, hz + 0.25), Material::Concrete, [0.68, 0.65, 0.60], 0.4);
        m.add_box(Vec3::new(-hx - 0.25, h + 0.35, -hz - 0.25), Vec3::new(hx + 0.25, h + 0.85, -hz + 0.15), Material::HouseWall, [0.85, 0.80, 0.72], 0.5);
        m.add_box(Vec3::new(-hx - 0.25, h + 0.35, hz - 0.15), Vec3::new(hx + 0.25, h + 0.85, hz + 0.25), Material::HouseWall, [0.85, 0.80, 0.72], 0.5);
        m.add_box(Vec3::new(-hx - 0.25, h + 0.35, -hz), Vec3::new(-hx + 0.15, h + 0.85, hz), Material::HouseWall, [0.85, 0.80, 0.72], 0.5);
        m.add_box(Vec3::new(hx - 0.15, h + 0.35, -hz), Vec3::new(hx + 0.25, h + 0.85, hz), Material::HouseWall, [0.85, 0.80, 0.72], 0.5);

        // --- Interior walls dividing house into 4 tactical rooms ---
        let iw = 0.28;
        // East-west divider along Z = 0 with central open arch & breach panel on east side
        m.add_box(Vec3::new(-hx + wt, 0.0, -iw * 0.5), Vec3::new(-3.4, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);
        // Interior wood door on west side (-3.4..-1.5)
        m.add_door(Vec3::new(-3.38, 0.0, -0.07), Vec3::new(-1.52, door_h, 0.07));
        m.add_box(Vec3::new(-3.4, door_h, -iw * 0.5), Vec3::new(-1.5, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);
        // Open center doorway (-1.5..1.5)
        m.add_box(Vec3::new(-1.5, door_h, -iw * 0.5), Vec3::new(1.5, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);
        m.add_box(Vec3::new(1.5, 0.0, -iw * 0.5), Vec3::new(3.2, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);
        // Interior breachable wall panel (3.2..5.6)
        m.add_breach_panel(Vec3::new(3.2, 0.0, -0.08), Vec3::new(5.6, 2.55, 0.08));
        m.add_box(Vec3::new(3.2, 2.55, -iw * 0.5), Vec3::new(5.6, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);
        m.add_box(Vec3::new(5.6, 0.0, -iw * 0.5), Vec3::new(hx - wt, h, iw * 0.5), Material::HouseWall, interior_tint, 0.5);

        // Short north-south room dividers along X = -0.2 (leaving openings)
        m.add_box(Vec3::new(-0.15, 0.0, 2.4), Vec3::new(0.15, h, hz - wt), Material::HouseWall, interior_tint, 0.5);
        m.add_box(Vec3::new(-0.15, 0.0, -hz + wt), Vec3::new(0.15, h, -2.5), Material::HouseWall, interior_tint, 0.5);
        // One more interior wooden door into NW storage room
        m.add_door(Vec3::new(-0.07, 0.0, -2.48), Vec3::new(0.07, door_h, -0.8));
        m.add_box(Vec3::new(-0.15, door_h, -2.5), Vec3::new(0.15, h, -0.8), Material::HouseWall, interior_tint, 0.5);

        // Interior tactical wooden crates (penetrable cover inside house)
        m.add_wood_crate(Vec3::new(-5.8, 0.0, 2.2), Vec3::new(1.4, 1.15, 1.4));
        m.add_wood_crate(Vec3::new(4.9, 0.0, 3.0), Vec3::new(1.3, 1.05, 1.3));
        m.add_wood_crate(Vec3::new(4.9, 1.05, 3.0), Vec3::new(0.9, 0.85, 0.9));
        m.add_wood_crate(Vec3::new(-5.4, 0.0, -3.7), Vec3::new(1.6, 1.1, 1.1));
        m.add_wood_crate(Vec3::new(5.5, 0.0, -3.9), Vec3::new(1.3, 1.15, 1.3));

        // -------------------------------------------------------------------
        // 3. Exterior Concrete Jersey Barriers (bullet-stopping hard cover)
        // -------------------------------------------------------------------
        let barrier_tint = [0.80, 0.80, 0.77];
        // South courtyard approach
        m.add_box(Vec3::new(-7.4, 0.0, 9.6), Vec3::new(-3.8, 1.15, 10.35), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(3.8, 0.0, 9.6), Vec3::new(7.4, 1.15, 10.35), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(-1.5, 0.0, 11.4), Vec3::new(1.5, 0.95, 12.1), Material::Concrete, barrier_tint, 0.7);

        // North alley concrete cover
        m.add_box(Vec3::new(-7.2, 0.0, -10.3), Vec3::new(-3.8, 1.15, -9.6), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(3.8, 0.0, -10.3), Vec3::new(7.2, 1.15, -9.6), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(-1.6, 0.0, -12.6), Vec3::new(1.6, 1.15, -11.9), Material::Concrete, barrier_tint, 0.7);

        // West & East alleyways cover
        m.add_box(Vec3::new(-13.6, 0.0, -2.6), Vec3::new(-12.9, 1.2, 1.2), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(12.9, 0.0, -1.8), Vec3::new(13.6, 1.2, 2.0), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(-14.0, 0.0, 5.2), Vec3::new(-10.8, 1.15, 5.9), Material::Concrete, barrier_tint, 0.7);
        m.add_box(Vec3::new(10.8, 0.0, -6.4), Vec3::new(14.0, 1.15, -5.7), Material::Concrete, barrier_tint, 0.7);

        // -------------------------------------------------------------------
        // 4. Exterior Wooden Crates & Pallets (bullet-penetrable cover)
        // -------------------------------------------------------------------
        m.add_wood_crate(Vec3::new(-11.4, 0.0, 11.2), Vec3::new(1.5, 1.25, 1.5));
        m.add_wood_crate(Vec3::new(-11.2, 1.25, 11.2), Vec3::new(1.0, 0.9, 1.0));
        m.add_wood_crate(Vec3::new(10.8, 0.0, 11.0), Vec3::new(1.6, 1.2, 1.6));
        m.add_wood_crate(Vec3::new(12.5, 0.0, 11.2), Vec3::new(1.3, 1.0, 1.3));
        m.add_wood_crate(Vec3::new(-15.2, 0.0, -8.5), Vec3::new(1.5, 1.2, 1.5));
        m.add_wood_crate(Vec3::new(14.4, 0.0, 5.0), Vec3::new(1.4, 1.2, 1.4));
        m.add_wood_crate(Vec3::new(14.4, 1.2, 5.0), Vec3::new(1.0, 0.9, 1.0));
        m.add_wood_crate(Vec3::new(-10.4, 0.0, -13.2), Vec3::new(1.5, 1.15, 1.5));
        m.add_wood_crate(Vec3::new(10.2, 0.0, -13.0), Vec3::new(1.5, 1.15, 1.5));

        // -------------------------------------------------------------------
        // 5. Corner Guard Structures / Flanking Sheds
        // -------------------------------------------------------------------
        // NW concrete guard booth with breachable front panel
        m.add_box(Vec3::new(-17.8, 0.0, -16.8), Vec3::new(-13.2, 3.0, -16.3), Material::Concrete, [0.84, 0.80, 0.74], 0.5);
        m.add_box(Vec3::new(-17.8, 0.0, -16.8), Vec3::new(-17.3, 3.0, -12.0), Material::Concrete, [0.84, 0.80, 0.74], 0.5);
        m.add_breach_panel(Vec3::new(-13.5, 0.0, -16.3), Vec3::new(-13.2, 2.5, -13.8));
        m.add_box(Vec3::new(-17.8, 3.0, -16.8), Vec3::new(-12.9, 3.3, -11.7), Material::Metal, [0.46, 0.48, 0.46], 0.5);

        // NE tactical watch wall + steel drums
        m.add_box(Vec3::new(12.8, 0.0, -16.8), Vec3::new(13.3, 2.8, -11.5), Material::Concrete, [0.84, 0.80, 0.74], 0.5);
        m.add_breach_panel(Vec3::new(13.3, 0.0, -11.9), Vec3::new(15.7, 2.4, -11.5));
        m.add_box(Vec3::new(15.7, 0.0, -11.9), Vec3::new(19.4, 2.8, -11.5), Material::Concrete, [0.84, 0.80, 0.74], 0.5);

        // Steel barrels (solid metal cover)
        m.add_box(Vec3::new(-9.6, 0.0, 4.8), Vec3::new(-8.9, 1.05, 5.5), Material::Metal, [0.76, 0.34, 0.24], 1.0);
        m.add_box(Vec3::new(-9.6, 0.0, 3.9), Vec3::new(-8.9, 1.05, 4.6), Material::Metal, [0.42, 0.50, 0.38], 1.0);
        m.add_box(Vec3::new(9.2, 0.0, -4.6), Vec3::new(9.9, 1.05, -3.9), Material::Metal, [0.76, 0.34, 0.24], 1.0);
        m.add_box(Vec3::new(9.2, 0.0, 5.2), Vec3::new(9.9, 1.05, 5.9), Material::Metal, [0.42, 0.50, 0.38], 1.0);

        // Small courtyard archway pillar pair on south-west & south-east flanks for visual landmarks
        m.add_box(Vec3::new(-10.0, 0.0, 14.0), Vec3::new(-9.2, 3.4, 14.8), Material::Concrete, [0.84, 0.80, 0.74], 0.6);
        m.add_box(Vec3::new(9.2, 0.0, 14.0), Vec3::new(10.0, 3.4, 14.8), Material::Concrete, [0.84, 0.80, 0.74], 0.6);

        m
    }

    fn add_box(&mut self, min: Vec3, max: Vec3, mat: Material, tint: [f32; 3], uv_scale: f32) {
        let id = self.next_id;
        self.next_id += 1;
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat,
            hp: f32::INFINITY,
            max_hp: f32::INFINITY,
            alive: true,
            tint,
            uv_scale,
        });
    }

    fn add_wood_crate(&mut self, min: Vec3, size: Vec3) {
        self.add_box(min, min + size, Material::Wood, [0.95, 0.86, 0.72], 0.85);
    }

    fn add_door(&mut self, min: Vec3, max: Vec3) {
        let id = self.next_id;
        self.next_id += 1;
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat: Material::Door,
            hp: 75.0,
            max_hp: 75.0,
            alive: true,
            tint: [0.95, 0.84, 0.70],
            uv_scale: 0.6,
        });
    }

    fn add_breach_panel(&mut self, min: Vec3, max: Vec3) {
        let id = self.next_id;
        self.next_id += 1;
        self.blocks.push(Block {
            id,
            bounds: Aabb::new(min, max),
            mat: Material::BreachPanel,
            hp: 150.0,
            max_hp: 150.0,
            alive: true,
            tint: [1.0, 0.96, 0.88],
            uv_scale: 0.45,
        });
    }

    /// Restore all destructible doors and breachable panels (for restart).
    pub fn reset_destructibles(&mut self) {
        let mut changed = false;
        for b in &mut self.blocks {
            if b.is_dynamic() {
                if !b.alive || b.hp < b.max_hp {
                    b.alive = true;
                    b.hp = b.max_hp;
                    changed = true;
                }
            }
        }
        if changed {
            self.geometry_version = self.geometry_version.wrapping_add(1);
        }
    }

    /// Damage a block; returns `Some((center, mat))` if the block was destroyed.
    pub fn damage_block(&mut self, index: usize, dmg: f32) -> Option<(Vec3, Material)> {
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
            self.geometry_version = self.geometry_version.wrapping_add(1);
            return Some((c, mat));
        }
        None
    }

    /// Destroy every door and breachable panel overlapping the explosion sphere.
    /// Returns list of `(center, size, material)` for spawning debris particles.
    pub fn blast_destructibles(&mut self, center: Vec3, radius: f32) -> Vec<(Vec3, Vec3, Material)> {
        let r2 = radius * radius;
        let mut destroyed = Vec::new();
        for b in &mut self.blocks {
            if !b.alive || !b.mat.destructible_by_blast() {
                continue;
            }
            // Closest point on AABB to blast center
            let cx = clamp(center.x, b.bounds.min.x, b.bounds.max.x);
            let cy = clamp(center.y, b.bounds.min.y, b.bounds.max.y);
            let cz = clamp(center.z, b.bounds.min.z, b.bounds.max.z);
            let d2 = (Vec3::new(cx, cy, cz) - center).len_sq();
            if d2 <= r2 {
                b.alive = false;
                b.hp = 0.0;
                destroyed.push((b.bounds.center(), b.bounds.size(), b.mat));
            }
        }
        if !destroyed.is_empty() {
            self.geometry_version = self.geometry_version.wrapping_add(1);
        }
        destroyed
    }

    /// Cast a line segment `origin -> origin + dir * max_dist` and collect all hits sorted by distance.
    /// Includes ground plane `y = 0` when descending.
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
            if !b.alive {
                continue;
            }
            if let Some((t_enter, _t_exit, normal)) = b.bounds.intersect_segment(origin, dir, max_dist) {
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

    /// Return the closest solid hit along segment.
    pub fn raycast_closest(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
        self.raycast_all(origin, dir, max_dist).into_iter().next()
    }

    /// Quick line-of-sight check between two points (ignores penetrable doors/breach panels? No: solid cover blocks LoS!).
    pub fn has_line_of_sight(&self, a: Vec3, b: Vec3) -> bool {
        let delta = b - a;
        let dist = delta.len();
        if dist < 1e-4 {
            return true;
        }
        let dir = delta * (1.0 / dist);
        for blk in &self.blocks {
            if !blk.alive {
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

    /// Resolve horizontal + vertical collision for a cylinder (`pos` is feet center).
    /// Returns adjusted position and whether entity is resting on ground/crate.
    pub fn resolve_cylinder(&self, mut pos: Vec3, radius: f32, height: f32) -> (Vec3, bool) {
        let mut grounded = false;

        if pos.y <= 0.0 {
            pos.y = 0.0;
            grounded = true;
        }

        // Two relaxation passes keep corners smooth.
        for _ in 0..2 {
            for b in &self.blocks {
                if !b.alive {
                    continue;
                }
                // Check vertical overlap first
                if pos.y >= b.bounds.max.y || pos.y + height <= b.bounds.min.y {
                    continue;
                }
                // Closest XZ point on block to entity center
                let cx = clamp(pos.x, b.bounds.min.x, b.bounds.max.x);
                let cz = clamp(pos.z, b.bounds.min.z, b.bounds.max.z);
                let dx = pos.x - cx;
                let dz = pos.z - cz;
                let d2 = dx * dx + dz * dz;

                if d2 < radius * radius {
                    // Allow stepping onto low blocks (<= 0.45m) or landing on top of crates/barriers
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
                        // Inside box: push out along nearest horizontal face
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

        // Clamp inside outer bounds as final safeguard
        pos.x = clamp(pos.x, -ARENA_HALF_X + 0.8, ARENA_HALF_X - 0.8);
        pos.z = clamp(pos.z, -ARENA_HALF_Z + 0.8, ARENA_HALF_Z - 0.8);
        (pos, grounded)
    }

    pub fn alive_doors(&self) -> usize {
        self.blocks.iter().filter(|b| b.alive && b.mat == Material::Door).count()
    }

    pub fn alive_breach_panels(&self) -> usize {
        self.blocks.iter().filter(|b| b.alive && b.mat == Material::BreachPanel).count()
    }
}
