//! The world in memory: tiles, the header metadata the client is told about, and the objects
//! that ride alongside tile sections.
//!
//! Loaded from a real Terraria 1.4.6.2 `.wld` save by [`wld`]; layout transcribed from
//! `Terraria.IO.WorldFile` in the 1.4.6.2 build (see `wld.rs` for the field-by-field citations).

pub mod wld;

use mawrustia_proto::packets::{WorldData, WorldFlags};
use mawrustia_proto::section::{
    ChestInfo, SECTION_HEIGHT, SECTION_WIDTH, SectionBounds, SectionExtras, SignInfo,
};
use mawrustia_proto::{ItemStack, Tile};

/// A placed chest: its anchor tile, its name, and its slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chest {
    pub x: i16,
    pub y: i16,
    pub name: String,
    pub items: Vec<ItemStack>,
}

impl Chest {
    fn info(&self, id: i16) -> ChestInfo {
        ChestInfo {
            id,
            x: self.x,
            y: self.y,
            name: self.name.clone(),
        }
    }
}

/// A placed sign or tombstone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sign {
    pub x: i16,
    pub y: i16,
    pub text: String,
}

impl Sign {
    fn info(&self, id: i16) -> SignInfo {
        SignInfo {
            id,
            x: self.x,
            y: self.y,
            text: self.text.clone(),
        }
    }
}

/// The seed flags a world was generated with, as stored in the header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SecretSeeds {
    pub drunk: bool,
    pub get_good: bool,
    pub tenth_anniversary: bool,
    pub dont_starve: bool,
    pub not_the_bees: bool,
    pub remix: bool,
    pub no_traps: bool,
    pub everything: bool,
    pub skyblock: bool,
    pub vampire: bool,
    pub infected: bool,
    pub team_based_spawns: bool,
    pub dual_dungeons: bool,
    pub more_lightning: bool,
    pub no_lightning: bool,
    /// New in 1.4.6 ("creepy crawlies"): the header flag that drives `WorldFlag::NoSpidersSeed`.
    pub no_spiders: bool,
}

/// A loaded world.
#[derive(Debug, Clone)]
pub struct World {
    width: i32,
    height: i32,
    /// Row-major: `tiles[y * width + x]`.
    tiles: Vec<Tile>,

    pub name: String,
    pub seed_text: String,
    pub world_gen_version: u64,
    pub unique_id: [u8; 16],
    pub id: i32,
    pub game_mode: u8,

    pub spawn_x: i16,
    pub spawn_y: i16,
    pub surface: i16,
    pub rock_layer: i16,

    pub time: i32,
    pub day_time: bool,
    pub moon_phase: u8,
    pub blood_moon: bool,
    pub eclipse: bool,

    pub dungeon_x: i16,
    pub dungeon_y: i16,

    pub moon_type: u8,
    pub tree_x: [i32; 3],
    pub tree_style: [u8; 4],
    pub cave_back_x: [i32; 3],
    pub cave_back_style: [u8; 4],
    pub ice_back_style: u8,
    pub jungle_back_style: u8,
    pub hell_back_style: u8,
    /// Background styles in packet-7 order (`WorldGen.setBG` slot -> packet slot).
    pub backgrounds: [u8; 13],
    pub tree_tops: [u8; 13],
    pub num_clouds: u8,

    pub wind: f32,
    pub raining: bool,
    pub max_rain: f32,
    pub sandstorm_intended_severity: f32,

    /// copper, iron, silver, gold, cobalt, mythril, adamantite.
    pub ore_tiers: [i16; 7],
    pub sundial_cooldown: u8,
    pub moondial_cooldown: u8,
    pub invasion_type: i8,

    /// Everything packet `7` reports in its eleven flag bytes.
    pub flags: WorldFlags,
    pub secret_seeds: SecretSeeds,

    pub extra_spawn_points: Vec<(i16, i16)>,

    pub chests: Vec<Option<Chest>>,
    pub signs: Vec<Option<Sign>>,
}

impl World {
    /// An all-air world with default metadata, used by tests and as the base for small fixtures.
    pub fn empty(width: i32, height: i32, name: impl Into<String>) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let count = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            tiles: vec![Tile::AIR; count],
            name: name.into(),
            seed_text: String::new(),
            world_gen_version: 0,
            unique_id: [0; 16],
            id: 0,
            game_mode: 0,
            spawn_x: (width / 2).clamp(0, i16::MAX as i32) as i16,
            spawn_y: (height / 5).clamp(0, i16::MAX as i32) as i16,
            surface: (height / 3).clamp(0, i16::MAX as i32) as i16,
            rock_layer: (height / 2).clamp(0, i16::MAX as i32) as i16,
            time: 13500,
            day_time: true,
            moon_phase: 0,
            blood_moon: false,
            eclipse: false,
            dungeon_x: 0,
            dungeon_y: 0,
            moon_type: 0,
            tree_x: [width, width, width],
            tree_style: [0; 4],
            cave_back_x: [width, width, width],
            cave_back_style: [0; 4],
            ice_back_style: 0,
            jungle_back_style: 0,
            hell_back_style: 0,
            backgrounds: [0; 13],
            tree_tops: [0; 13],
            num_clouds: 0,
            wind: 0.0,
            raining: false,
            max_rain: 0.0,
            sandstorm_intended_severity: 0.0,
            ore_tiers: [-1; 7],
            sundial_cooldown: 0,
            moondial_cooldown: 0,
            invasion_type: 0,
            flags: WorldFlags::default(),
            secret_seeds: SecretSeeds::default(),
            extra_spawn_points: Vec::new(),
            chests: Vec::new(),
            signs: Vec::new(),
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    /// The tile at `(x, y)`, or air outside the world.
    pub fn tile(&self, x: i32, y: i32) -> Tile {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return Tile::AIR;
        }
        self.tiles[y as usize * self.width as usize + x as usize]
    }

    pub fn set_tile(&mut self, x: i32, y: i32, tile: Tile) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        self.tiles[y as usize * self.width as usize + x as usize] = tile;
    }

    pub fn sections_x(&self) -> i32 {
        (self.width + SECTION_WIDTH - 1) / SECTION_WIDTH
    }

    pub fn sections_y(&self) -> i32 {
        (self.height + SECTION_HEIGHT - 1) / SECTION_HEIGHT
    }

    /// Which 200x150 section contains tile `(x, y)`.
    pub fn section_of(&self, x: i32, y: i32) -> (i32, i32) {
        (x.div_euclid(SECTION_WIDTH), y.div_euclid(SECTION_HEIGHT))
    }

    /// The rectangle section `(sx, sy)` covers, clipped to the world.
    pub fn section_bounds(&self, sx: i32, sy: i32) -> SectionBounds {
        let x = sx * SECTION_WIDTH;
        let y = sy * SECTION_HEIGHT;
        let w = (self.width - x).clamp(0, SECTION_WIDTH);
        let h = (self.height - y).clamp(0, SECTION_HEIGHT);
        SectionBounds {
            x,
            y,
            width: w as i16,
            height: h as i16,
        }
    }

    /// The chests and signs whose anchor tile falls inside `bounds`, in the row-major order vanilla
    /// collects them.
    pub fn extras_for(&self, bounds: SectionBounds) -> SectionExtras {
        let contains = |x: i16, y: i16| {
            let (x, y) = (i32::from(x), i32::from(y));
            x >= bounds.x
                && x < bounds.x + i32::from(bounds.width)
                && y >= bounds.y
                && y < bounds.y + i32::from(bounds.height)
        };
        let mut chests: Vec<ChestInfo> = self
            .chests
            .iter()
            .enumerate()
            .filter_map(|(id, slot)| slot.as_ref().map(|c| c.info(id as i16)))
            .filter(|c| contains(c.x, c.y))
            .collect();
        let mut signs: Vec<SignInfo> = self
            .signs
            .iter()
            .enumerate()
            .filter_map(|(id, slot)| slot.as_ref().map(|s| s.info(id as i16)))
            .filter(|s| contains(s.x, s.y))
            .collect();
        chests.sort_by_key(|c| (c.y, c.x));
        signs.sort_by_key(|s| (s.y, s.x));
        SectionExtras {
            chests,
            signs,
            tile_entities: Vec::new(),
        }
    }

    /// Packet `7` for this world.
    ///
    /// The progression flags come straight from the header walk; the seed flags are re-derived
    /// from [`SecretSeeds`] so the two cannot disagree about what seed the world was generated
    /// with.
    pub fn world_data(&self) -> WorldData {
        use mawrustia_proto::packets::WorldFlag as F;
        let mut flags = self.flags;
        for (flag, on) in [
            (F::DrunkWorld, self.secret_seeds.drunk),
            (F::GetGoodWorld, self.secret_seeds.get_good),
            (F::TenthAnniversary, self.secret_seeds.tenth_anniversary),
            (F::DontStarve, self.secret_seeds.dont_starve),
            (F::NotTheBees, self.secret_seeds.not_the_bees),
            (F::RemixWorld, self.secret_seeds.remix),
            (F::NoTrapsWorld, self.secret_seeds.no_traps),
            (F::ZenithWorld, self.secret_seeds.everything),
            (F::SkyblockWorld, self.secret_seeds.skyblock),
            (F::VampireSeed, self.secret_seeds.vampire),
            (F::InfectedSeed, self.secret_seeds.infected),
            (F::TeamBasedSpawnsSeed, self.secret_seeds.team_based_spawns),
            (F::DualDungeonsSeed, self.secret_seeds.dual_dungeons),
            (F::MoreLightningSeed, self.secret_seeds.more_lightning),
            (F::NoLightningSeed, self.secret_seeds.no_lightning),
            (F::NoSpidersSeed, self.secret_seeds.no_spiders),
        ] {
            flags.set_flag(flag, on);
        }

        WorldData {
            time: self.time,
            day_time: self.day_time,
            blood_moon: self.blood_moon,
            eclipse: self.eclipse,
            moon_phase: self.moon_phase,
            max_tiles_x: self.width as i16,
            max_tiles_y: self.height as i16,
            spawn_tile_x: self.spawn_x,
            spawn_tile_y: self.spawn_y,
            world_surface: self.surface,
            rock_layer: self.rock_layer,
            world_id: self.id,
            world_name: self.name.clone(),
            game_mode: self.game_mode,
            unique_id: self.unique_id,
            world_gen_version: self.world_gen_version,
            moon_type: self.moon_type,
            backgrounds: self.backgrounds,
            ice_back_style: self.ice_back_style,
            jungle_back_style: self.jungle_back_style,
            hell_back_style: self.hell_back_style,
            wind_speed_target: self.wind,
            num_clouds: self.num_clouds,
            tree_x: self.tree_x,
            tree_style: self.tree_style,
            cave_back_x: self.cave_back_x,
            cave_back_style: self.cave_back_style,
            tree_tops: self.tree_tops,
            max_raining: if self.raining { self.max_rain } else { 0.0 },
            flags,
            sundial_cooldown: self.sundial_cooldown,
            moondial_cooldown: self.moondial_cooldown,
            ore_tiers: self.ore_tiers,
            invasion_type: self.invasion_type,
            lobby_id: 0,
            sandstorm_severity: self.sandstorm_intended_severity,
            extra_spawn_points: self.extra_spawn_points.clone(),
            dungeon_x: self.dungeon_x,
            dungeon_y: self.dungeon_y,
        }
    }
}

#[cfg(test)]
mod tests {
    use mawrustia_proto::packets::WorldFlag;

    use super::*;

    fn chest(x: i16, y: i16, name: &str) -> Chest {
        Chest {
            x,
            y,
            name: name.to_string(),
            items: Vec::new(),
        }
    }

    fn sign(x: i16, y: i16, text: &str) -> Sign {
        Sign {
            x,
            y,
            text: text.to_string(),
        }
    }

    #[test]
    fn sections_round_up_and_the_last_one_is_clipped_to_the_world() {
        let world = World::empty(210, 160, "edge");
        assert_eq!((world.sections_x(), world.sections_y()), (2, 2));
        let corner = world.section_bounds(1, 1);
        assert_eq!((corner.x, corner.y), (200, 150));
        assert_eq!((corner.width, corner.height), (10, 10));
        let full = world.section_bounds(0, 0);
        assert_eq!((full.width, full.height), (200, 150));
    }

    #[test]
    fn section_of_keeps_negative_coordinates_in_the_section_before_zero() {
        let world = World::empty(4200, 1200, "sections");
        assert_eq!(world.section_of(0, 0), (0, 0));
        assert_eq!(world.section_of(199, 149), (0, 0));
        assert_eq!(world.section_of(200, 150), (1, 1));
        assert_eq!(world.section_of(-1, -1), (-1, -1));
    }

    #[test]
    fn extras_for_carries_only_the_objects_anchored_inside_the_bounds() {
        let mut world = World::empty(400, 300, "extras");
        world.chests = vec![
            Some(chest(10, 20, "near")),
            Some(chest(250, 200, "far right")),
            None,
        ];
        world.signs = vec![Some(sign(5, 5, "near")), Some(sign(300, 250, "corner"))];

        let first = world.extras_for(world.section_bounds(0, 0));
        assert_eq!(first.chests.len(), 1);
        assert_eq!(first.chests[0].name, "near");
        assert_eq!(first.chests[0].id, 0);
        assert_eq!(first.signs.len(), 1);
        assert!(first.tile_entities.is_empty());

        let corner = world.extras_for(world.section_bounds(1, 1));
        assert_eq!(corner.chests.len(), 1);
        assert_eq!(corner.chests[0].id, 1);
        assert_eq!(corner.signs.len(), 1);
        assert_eq!(corner.signs[0].id, 1);
    }

    #[test]
    fn extras_for_orders_the_objects_the_way_vanilla_collects_them() {
        let mut world = World::empty(200, 150, "order");
        world.chests = vec![
            Some(chest(50, 90, "low")),
            Some(chest(120, 10, "high")),
            Some(chest(10, 90, "left")),
        ];
        let extras = world.extras_for(world.section_bounds(0, 0));
        let names: Vec<&str> = extras.chests.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["high", "left", "low"]);
    }

    #[test]
    fn world_data_reports_the_seed_flags_and_the_geometry_the_client_is_told() {
        let mut world = World::empty(4200, 1200, "flags");
        world.secret_seeds.no_spiders = true;
        world.secret_seeds.drunk = true;
        world.set_tile(
            7,
            9,
            Tile {
                block: 2,
                ..Tile::AIR
            },
        );

        let data = world.world_data();
        assert_eq!(data.world_name, "flags");
        assert_eq!((data.max_tiles_x, data.max_tiles_y), (4200, 1200));
        assert_eq!(
            (data.spawn_tile_x, data.spawn_tile_y),
            (world.spawn_x, world.spawn_y)
        );
        assert!(data.flags.has_flag(WorldFlag::NoSpidersSeed));
        assert!(data.flags.has_flag(WorldFlag::DrunkWorld));
        assert_eq!(world.tile(7, 9).block, 2);
        assert_eq!(world.tile(-1, 0), Tile::AIR);
    }

    #[test]
    fn a_seed_flag_the_header_never_mentioned_stays_off() {
        let world = World::empty(200, 150, "plain");
        let data = world.world_data();
        assert!(!data.flags.has_flag(WorldFlag::NoSpidersSeed));
        assert!(!data.flags.has_flag(WorldFlag::ZenithWorld));
    }
}
