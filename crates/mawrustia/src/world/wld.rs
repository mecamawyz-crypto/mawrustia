//! Reader for Terraria's `.wld` save format, transcribed against the 1.4.6.2 build
//! (`Terraria.IO.WorldFile`: `LoadFileFormatHeader`, `LoadHeader`, `LoadWorldFlags`,
//! `LoadWorldTiles`, `LoadChests`, `LoadSigns`; save release 329).
//!
//! Tiles use the same flag chain as network sections, so [`mawrustia_proto::section::read_tile_with`]
//! is shared; the file walks columns while a section walks rows. The header is a positional walk
//! with no framing, so every field's width matters. Vanilla checks after `LoadHeader` that the
//! reader sits exactly on the tile section pointer (`WorldFile.cs:1779-1782`); this reader makes
//! the same check by slicing the header section at its boundaries and demanding the walk consume
//! every byte.

use std::path::Path;

use mawrustia_proto::packets::{WorldFlag, WorldFlags};
use mawrustia_proto::section::read_tile_with;
use mawrustia_proto::{ItemStack, PacketReader, ProtoError};

use super::{Chest, SecretSeeds, Sign, World};

/// Oldest save version this reader accepts (1.4.4 era onward).
pub const MIN_VERSION: i32 = 279;

/// Newest save version this reader knows: Terraria 1.4.6.2 writes and accepts release 329.
pub const MAX_VERSION: i32 = 329;

/// `"relogic"`, followed by a file-type byte.
const MAGIC: &[u8; 7] = b"relogic";
const FILE_TYPE_WORLD: u8 = 2;

#[derive(Debug, thiserror::Error)]
pub enum WldError {
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("not a Terraria world file (magic was {found:?})")]
    BadMagic { found: Vec<u8> },

    #[error("file type {found} is not a world (expected {FILE_TYPE_WORLD})")]
    NotAWorld { found: u8 },

    #[error("world format version {found} is too old; this reader handles {MIN_VERSION} and newer")]
    TooOld { found: i32 },

    #[error("world format version {found} is newer than this build knows ({MAX_VERSION})")]
    TooNew { found: i32 },

    #[error("world claims implausible dimensions {width}x{height}")]
    BadDimensions { width: i32, height: i32 },

    #[error("section pointer {index} is {pointer}, outside a {len}-byte file")]
    BadSectionPointer {
        index: usize,
        pointer: i64,
        len: usize,
    },

    #[error(
        "section pointer {index} is {pointer}, before section {prev_index}'s pointer {previous}; \
         the file's structure cannot be trusted"
    )]
    SectionPointersOutOfOrder {
        index: usize,
        pointer: i64,
        prev_index: usize,
        previous: i64,
    },

    #[error(
        "the {section} section ended with {left} bytes still unread before the next section; \
         this reader and the file disagree about its layout"
    )]
    SectionOutOfStep { section: &'static str, left: usize },

    #[error(
        "a list count of {count} at byte {at} is outside the plausible range for that list, so \
         the reader is no longer where it thinks it is"
    )]
    CountOutOfStep { at: usize, count: i64 },

    #[error(
        "the progression flags did not decode as flags (invasion type {invasion_type}, size \
         {invasion_size}); the header layout has changed and this reader is reading the wrong bytes"
    )]
    ProgressionOutOfStep {
        invasion_type: i32,
        invasion_size: i32,
    },

    #[error("tile data ended early: {decoded} of {expected} tiles")]
    TruncatedTiles { decoded: usize, expected: usize },

    #[error("malformed data at byte {offset}: {source}")]
    Decode {
        offset: usize,
        #[source]
        source: ProtoError,
    },
}

type Result<T> = std::result::Result<T, WldError>;

/// Read one field, tagging a protocol error with the byte it started at.
macro_rules! field {
    ($r:ident, $method:ident) => {{
        let at = $r.position();
        match $r.$method() {
            Ok(value) => value,
            Err(source) => return Err(WldError::Decode { offset: at, source }),
        }
    }};
    ($r:ident, bytes $count:expr) => {{
        let at = $r.position();
        match $r.bytes($count) {
            Ok(value) => value,
            Err(source) => return Err(WldError::Decode { offset: at, source }),
        }
    }};
}

/// Load a world from a `.wld` file.
pub fn load(path: &Path) -> Result<World> {
    let bytes = std::fs::read(path).map_err(|e| WldError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    parse(&bytes)
}

/// Parse an in-memory `.wld` image.
pub fn parse(bytes: &[u8]) -> Result<World> {
    let mut r = PacketReader::new(bytes);
    let file = read_file_header(&mut r, bytes.len())?;

    // The header runs from its own pointer up to the tile section's, exactly as `LoadWorld_Version2`
    // requires the reader to land on `positions[1]` after `LoadHeader`.
    let mut r = PacketReader::new(section(bytes, &file.sections, 0)?);
    let mut world = read_world_header(&mut r, file.version)?;
    if !r.is_empty() {
        return Err(WldError::SectionOutOfStep {
            section: "world header",
            left: r.remaining(),
        });
    }

    let mut r = PacketReader::new(section(bytes, &file.sections, 1)?);
    read_tiles(&mut r, &mut world, &file.importance)?;
    if !r.is_empty() {
        return Err(WldError::SectionOutOfStep {
            section: "tile",
            left: r.remaining(),
        });
    }

    // `read_file_header` guarantees at least four pointers: header, tiles, chests, signs.
    let mut r = PacketReader::new(section(bytes, &file.sections, 2)?);
    world.chests = read_chests(&mut r, file.version)?;
    if !r.is_empty() {
        return Err(WldError::SectionOutOfStep {
            section: "chest",
            left: r.remaining(),
        });
    }

    let mut r = PacketReader::new(section(bytes, &file.sections, 3)?);
    world.signs = read_signs(&mut r)?;
    if !r.is_empty() {
        return Err(WldError::SectionOutOfStep {
            section: "sign",
            left: r.remaining(),
        });
    }

    Ok(world)
}

/// The bytes of section `index`, running to the next section's pointer or the end of the file.
///
/// Every pointer was checked in [`read_file_header`] to be non-negative, inside the file and
/// non-decreasing, so the slice cannot be inverted or out of bounds.
fn section<'a>(bytes: &'a [u8], sections: &[i32], index: usize) -> Result<&'a [u8]> {
    let start = sections[index] as usize;
    let end = sections.get(index + 1).map_or(bytes.len(), |&p| p as usize);
    bytes.get(start..end).ok_or(WldError::BadSectionPointer {
        index,
        pointer: sections[index] as i64,
        len: bytes.len(),
    })
}

struct FileHeader {
    version: i32,
    sections: Vec<i32>,
    /// One flag per tile type: whether it stores frame coordinates.
    importance: Vec<bool>,
}

/// `WorldFile.LoadFileFormatHeader`: release, metadata, section pointer table, and the packed
/// frame-importance bitset.
fn read_file_header(r: &mut PacketReader<'_>, len: usize) -> Result<FileHeader> {
    let version = field!(r, i32);
    if version < MIN_VERSION {
        return Err(WldError::TooOld { found: version });
    }
    if version > MAX_VERSION {
        return Err(WldError::TooNew { found: version });
    }

    let magic = field!(r, bytes 7);
    if magic != MAGIC {
        return Err(WldError::BadMagic {
            found: magic.to_vec(),
        });
    }
    let file_type = field!(r, u8);
    if file_type != FILE_TYPE_WORLD {
        return Err(WldError::NotAWorld { found: file_type });
    }
    // FileMetadata.Read: revision and favorite, neither of which this server uses.
    let _revision = field!(r, u32);
    let _favorite = field!(r, u64);

    let section_count = field!(r, i16);
    if section_count < 4 {
        return Err(WldError::BadSectionPointer {
            index: 0,
            pointer: i64::from(section_count),
            len,
        });
    }
    let mut sections = Vec::with_capacity(section_count as usize);
    for index in 0..section_count as usize {
        let pointer = field!(r, i32);
        if pointer < 0 || pointer as usize > len {
            return Err(WldError::BadSectionPointer {
                index,
                pointer: i64::from(pointer),
                len,
            });
        }
        if let Some(&previous) = sections.last()
            && pointer < previous
        {
            return Err(WldError::SectionPointersOutOfOrder {
                index,
                pointer: i64::from(pointer),
                prev_index: index - 1,
                previous: i64::from(previous),
            });
        }
        sections.push(pointer);
    }

    // The writer starts its mask at 0x80 as a sentinel so the first entry pulls a byte and uses bit
    // 0, then walks 1, 2, 4 ... 0x80 before pulling the next.
    let mask_count = field!(r, u16) as usize;
    let mut importance = Vec::with_capacity(mask_count);
    let mut current = 0u8;
    let mut bit = 0x80u8;
    for _ in 0..mask_count {
        if bit == 0x80 {
            current = field!(r, u8);
            bit = 1;
        } else {
            bit <<= 1;
        }
        importance.push(current & bit != 0);
    }

    Ok(FileHeader {
        version,
        sections,
        importance,
    })
}

/// Walk the header once, collecting the metadata packet 7 reports and the flags it carries.
///
/// Field order is `WorldFile.LoadHeader` (`WorldFile.cs:1959-1986`) followed by
/// `WorldFile.LoadWorldFlags` (`WorldFile.cs:1988-2526`), with one branch per version gate that
/// can still be false at or above [`MIN_VERSION`] 279. Gates that lie below the floor (the 1.4.4
/// additions and earlier) are always true here.
fn read_world_header(r: &mut PacketReader<'_>, version: i32) -> Result<World> {
    use WorldFlag as F;

    // FileMetadata: magic, type, revision, favorite are consumed by `read_file_header`; here come
    // `LoadHeader`'s fields.
    let name = field!(r, string);
    let seed_text = field!(r, string);
    let world_gen_version = field!(r, u64);
    let unique_id_bytes = field!(r, bytes 16);
    let mut unique_id = [0u8; 16];
    unique_id.copy_from_slice(unique_id_bytes);
    let id = field!(r, i32);

    // The world rectangle in pixel coordinates; the tile dimensions follow it.
    for _ in 0..4 {
        let _ = field!(r, i32);
    }
    let height = field!(r, i32);
    let width = field!(r, i32);
    if !(10..=i32::from(i16::MAX)).contains(&width) || !(10..=i32::from(i16::MAX)).contains(&height)
    {
        return Err(WldError::BadDimensions { width, height });
    }

    // `LoadWorldFlags`, part 1: game mode and secret seeds.
    let mut seeds = SecretSeeds::default();
    let game_mode = field!(r, i32);
    seeds.drunk = field!(r, bool);
    seeds.get_good = field!(r, bool);
    seeds.tenth_anniversary = field!(r, bool);
    seeds.dont_starve = field!(r, bool);
    seeds.not_the_bees = field!(r, bool);
    seeds.remix = field!(r, bool);
    seeds.no_traps = field!(r, bool);
    seeds.everything = field!(r, bool);
    if version >= 302 {
        seeds.skyblock = field!(r, bool);
    }

    let _creation_time = field!(r, i64);
    if version >= 284 {
        let _last_played = field!(r, i64);
    }

    let moon_type = field!(r, u8);
    let mut tree_x = [0i32; 3];
    for slot in &mut tree_x {
        *slot = field!(r, i32);
    }
    let mut tree_style = [0u8; 4];
    for slot in &mut tree_style {
        *slot = field!(r, i32) as u8;
    }
    let mut cave_back_x = [0i32; 3];
    for slot in &mut cave_back_x {
        *slot = field!(r, i32);
    }
    let mut cave_back_style = [0u8; 4];
    for slot in &mut cave_back_style {
        *slot = field!(r, i32) as u8;
    }
    let ice_back_style = field!(r, i32) as u8;
    let jungle_back_style = field!(r, i32) as u8;
    let hell_back_style = field!(r, i32) as u8;

    let spawn_x = field!(r, i32);
    let spawn_y = field!(r, i32);
    let surface = field!(r, f64);
    let rock_layer = field!(r, f64);

    let time = field!(r, f64);
    let day_time = field!(r, bool);
    let moon_phase = field!(r, i32);
    let blood_moon = field!(r, bool);
    let eclipse = field!(r, bool);
    let dungeon_x = field!(r, i32);
    let dungeon_y = field!(r, i32);

    let mut flags = WorldFlags::default();
    flags.set_flag(F::Crimson, field!(r, bool));

    // Boss and event history, in the file's own order: ten boss flags, the slime king, three town
    // rescues, four invasions, then the orb and meteor state and the altar / hardmode block.
    for flag in [
        F::DownedBoss1,
        F::DownedBoss2,
        F::DownedBoss3,
        F::DownedQueenBee,
        F::DownedMech1,
        F::DownedMech2,
        F::DownedMech3,
        F::DownedMechAny,
        F::DownedPlantera,
        F::DownedGolem,
    ] {
        flags.set_flag(flag, field!(r, bool));
    }
    flags.set_flag(F::DownedKingSlime, field!(r, bool));
    let _saved_goblin = field!(r, bool);
    let _saved_wizard = field!(r, bool);
    let _saved_mechanic = field!(r, bool);
    flags.set_flag(F::DownedGoblins, field!(r, bool));
    flags.set_flag(F::DownedClown, field!(r, bool));
    flags.set_flag(F::DownedFrostLegion, field!(r, bool));
    flags.set_flag(F::DownedPirates, field!(r, bool));
    flags.set_flag(F::ShadowOrbSmashed, field!(r, bool));
    let _spawn_meteor = field!(r, bool);
    let _shadow_orb_count = field!(r, u8);
    let _altar_count = field!(r, i32);
    flags.set_flag(F::HardMode, field!(r, bool));
    let _after_party_of_doom = field!(r, bool);

    let _invasion_delay = field!(r, i32);
    let invasion_size = field!(r, i32);
    let invasion_type = field!(r, i32);
    let _invasion_x = field!(r, f64);
    // Reading a little further is how a misaligned walk is caught: if any field above were even
    // one byte out, these would not decode as an invasion.
    if !(0..=4).contains(&invasion_type) || !(0..=200_000).contains(&invasion_size) {
        return Err(WldError::ProgressionOutOfStep {
            invasion_type,
            invasion_size,
        });
    }

    let _slime_rain_time = field!(r, f64);
    let sundial_cooldown = field!(r, u8);
    let raining = field!(r, bool);
    let _rain_time = field!(r, i32);
    let max_rain = field!(r, f32);

    let mut ore_tiers = [-1i16; 7];
    // Hardmode ore tiers: cobalt, mythril, adamantite.
    for tier in &mut ore_tiers[4..7] {
        *tier = field!(r, i32) as i16;
    }

    // Backgrounds are stored in `WorldGen.setBG` slots: 0..=7 here (treeBG1, corrupt, jungle, snow,
    // hallow, crimson, desert, ocean); 8..=12 two hundred lines further down. Packet 7 sends them
    // as 0, 10, 11, 12, 1..=9 (`MessageBuffer.cs:522-534`), so each file byte lands in its packet
    // slot directly.
    let mut backgrounds = [0u8; 13];
    for slot in [0usize, 4, 5, 6, 7, 8, 9, 10] {
        backgrounds[slot] = field!(r, u8);
    }

    let _cloud_bg_active = field!(r, i32);
    // The file keeps a short, the packet sends a byte; saturate rather than wrap.
    let num_clouds = field!(r, i16).clamp(0, i16::from(u8::MAX)) as u8;
    let wind = field!(r, f32);

    // Angler quest finishers today: a list of names.
    let anglers = field!(r, i32);
    if !(0..=255).contains(&anglers) {
        return Err(WldError::CountOutOfStep {
            at: r.position(),
            count: i64::from(anglers),
        });
    }
    for _ in 0..anglers {
        let _ = field!(r, string);
    }
    let _saved_angler = field!(r, bool);
    let _angler_quest = field!(r, i32);
    let _saved_stylist = field!(r, bool);
    let _saved_tax_collector = field!(r, bool);
    let _saved_golfer = field!(r, bool);
    let _invasion_size_start = field!(r, i32);
    let _cultist_delay = field!(r, i32);

    // `BannerSystem.Load` (`BannerSystem.cs:188-217`): kill counts, then claimable banners from
    // release 289. The second list is a version gate that is easy to miss; getting it wrong shifts
    // every flag after it by two bytes.
    let banner_kinds = field!(r, i16);
    if !(0..=10_000).contains(&banner_kinds) {
        return Err(WldError::CountOutOfStep {
            at: r.position(),
            count: i64::from(banner_kinds),
        });
    }
    for _ in 0..banner_kinds {
        let _ = field!(r, i32);
    }
    if version >= 289 {
        let claimable = field!(r, i16);
        if !(0..=10_000).contains(&claimable) {
            return Err(WldError::CountOutOfStep {
                at: r.position(),
                count: i64::from(claimable),
            });
        }
        for _ in 0..claimable {
            let _ = field!(r, u16);
        }
    }

    flags.set_flag(F::FastForwardToDawn, field!(r, bool));

    // Late downed bosses, in file order.
    for flag in [
        F::DownedFishron,
        F::DownedMartians,
        F::DownedAncientCultist,
        F::DownedMoonLord,
        F::DownedHalloweenKing,
        F::DownedHalloweenTree,
        F::DownedChristmasIceQueen,
        F::DownedChristmasSantank,
        F::DownedChristmasTree,
    ] {
        flags.set_flag(flag, field!(r, bool));
    }
    // Lunar pillars: four downed flags reach the packet, the four "standing" flags and the
    // apocalypse marker follow and are read past.
    for flag in [
        F::DownedTowerSolar,
        F::DownedTowerVortex,
        F::DownedTowerNebula,
        F::DownedTowerStardust,
    ] {
        flags.set_flag(flag, field!(r, bool));
    }
    for _ in 0..5 {
        let _ = field!(r, bool);
    }

    // A party in progress: manual and genuine flags, cooldown, then the celebrating NPC ids.
    // `BirthdayParty.PartyIsUp` is true when a party is genuine, or when a manual one is on.
    let party_manual = field!(r, bool);
    let party_genuine = field!(r, bool);
    let _party_cooldown = field!(r, i32);
    let partiers = field!(r, i32);
    if !(0..=1_000).contains(&partiers) {
        return Err(WldError::CountOutOfStep {
            at: r.position(),
            count: i64::from(partiers),
        });
    }
    for _ in 0..partiers {
        let _ = field!(r, i32);
    }
    flags.set_flag(F::PartyIsUp, party_manual || party_genuine);

    // Sandstorm: happening, how long for, current severity, intended severity. Packet 7 carries
    // the last one.
    let sandstorm = field!(r, bool);
    let _sandstorm_time = field!(r, i32);
    let _sandstorm_severity = field!(r, f32);
    let sandstorm_intended_severity = field!(r, f32);
    flags.set_flag(F::Sandstorm, sandstorm);

    // `DD2Event.Load` (`DD2Event.cs`): the saved bartender, then the three tiers beaten.
    let _saved_bartender = field!(r, bool);
    for flag in [F::DownedArmyTier1, F::DownedArmyTier2, F::DownedArmyTier3] {
        flags.set_flag(flag, field!(r, bool));
    }

    // The other five background styles: setBG(8) mushroom, setBG(9) underworld, then treeBG2..4.
    backgrounds[11] = field!(r, u8);
    backgrounds[12] = field!(r, u8);
    backgrounds[1] = field!(r, u8);
    backgrounds[2] = field!(r, u8);
    backgrounds[3] = field!(r, u8);

    flags.set_flag(F::CombatBookUsed, field!(r, bool));

    // Lantern night: cooldown, genuine, manual, and whether the next night is genuine.
    let _lantern_cooldown = field!(r, i32);
    for _ in 0..3 {
        let _ = field!(r, bool);
    }

    // `TreeTopsInfo.Load` (`TreeTopsInfo.cs:50-62`): a count, then one int per area, stopping at
    // the 13 areas the class stores (`i < num && i < _variations.Length`).
    let tree_tops_count = field!(r, i32);
    let mut tree_tops = [0u8; 13];
    let stored = tree_tops_count.clamp(0, tree_tops.len() as i32);
    for slot in tree_tops.iter_mut().take(stored as usize) {
        *slot = field!(r, i32) as u8;
    }

    flags.set_flag(F::HalloweenToday, field!(r, bool));
    flags.set_flag(F::ChristmasToday, field!(r, bool));

    // The ore tiers the world generated with: copper, iron, silver, gold.
    for tier in &mut ore_tiers[0..4] {
        *tier = field!(r, i32) as i16;
    }

    flags.set_flag(F::BoughtCat, field!(r, bool));
    flags.set_flag(F::BoughtDog, field!(r, bool));
    flags.set_flag(F::BoughtBunny, field!(r, bool));

    flags.set_flag(F::DownedEmpressOfLight, field!(r, bool));
    flags.set_flag(F::DownedQueenSlime, field!(r, bool));
    flags.set_flag(F::DownedDeerclops, field!(r, bool));
    flags.set_flag(F::UnlockedSlimeBlueSpawn, field!(r, bool));

    // Eight town-NPC spawn unlocks. Only the Truffle's has a packet-7 bit (byte 9, bit 2); the
    // other seven are read to keep the walk aligned.
    let _unlocked_merchant = field!(r, bool);
    let _unlocked_demolitionist = field!(r, bool);
    let _unlocked_party_girl = field!(r, bool);
    let _unlocked_dye_trader = field!(r, bool);
    flags.set_flag(F::UnlockedTruffleSpawn, field!(r, bool));
    let _unlocked_arms_dealer = field!(r, bool);
    let _unlocked_nurse = field!(r, bool);
    let _unlocked_princess = field!(r, bool);

    flags.set_flag(F::CombatBookTwoUsed, field!(r, bool));
    flags.set_flag(F::PeddlersSatchelUsed, field!(r, bool));

    // Seven slime unlocks: green, old, purple, rainbow, red, yellow, copper.
    for flag in [
        F::UnlockedSlimeGreenSpawn,
        F::UnlockedSlimeOldSpawn,
        F::UnlockedSlimePurpleSpawn,
        F::UnlockedSlimeRainbowSpawn,
        F::UnlockedSlimeRedSpawn,
        F::UnlockedSlimeYellowSpawn,
        F::UnlockedSlimeCopperSpawn,
    ] {
        flags.set_flag(flag, field!(r, bool));
    }

    let moondial_cooldown = if version >= 264 {
        flags.set_flag(F::FastForwardToDusk, field!(r, bool));
        field!(r, u8)
    } else {
        0
    };

    if version >= 287 {
        flags.set_flag(F::HalloweenForever, field!(r, bool));
        flags.set_flag(F::ChristmasForever, field!(r, bool));
    }
    if version >= 288 {
        seeds.vampire = field!(r, bool);
    }
    if version >= 296 {
        seeds.infected = field!(r, bool);
    }
    if version >= 291 {
        let _meteor_shower_count = field!(r, i32);
        let _coin_rain = field!(r, i32);
    }
    let mut extra_spawn_points = Vec::new();
    if version >= 297 {
        seeds.team_based_spawns = field!(r, bool);
        // `ExtraSpawnPointManager.Read` (`ExtraSpawnPointManager.cs:437-448`): a byte count, then
        // signed 16-bit tile coordinates per extra spawn.
        let count = field!(r, u8);
        extra_spawn_points.reserve(usize::from(count));
        for _ in 0..count {
            let x = field!(r, i16);
            let y = field!(r, i16);
            extra_spawn_points.push((x, y));
        }
    }
    if version >= 304 {
        seeds.dual_dungeons = field!(r, bool);
    }
    if version >= 323 {
        seeds.more_lightning = field!(r, bool);
        seeds.no_lightning = field!(r, bool);
    }
    if version >= 328 {
        seeds.no_spiders = field!(r, bool);
    }
    if (299..313).contains(&version) {
        let _ = field!(r, u32);
    }
    if version >= 299 {
        // `WorldGen.Manifest`: a string this server does not use, read so the walk lands on the
        // tile section pointer.
        let _manifest = field!(r, string);
    }

    let mut world = World::empty(width, height, name);
    world.seed_text = seed_text;
    world.world_gen_version = world_gen_version;
    world.unique_id = unique_id;
    world.id = id;
    world.game_mode = game_mode.clamp(0, 3) as u8;
    world.spawn_x = spawn_x.clamp(0, width - 1) as i16;
    world.spawn_y = spawn_y.clamp(0, height - 1) as i16;
    world.surface = (surface as i32).clamp(0, height - 1) as i16;
    world.rock_layer = (rock_layer as i32).clamp(0, height - 1) as i16;
    world.time = time as i32;
    world.day_time = day_time;
    world.moon_phase = moon_phase.rem_euclid(8) as u8;
    world.blood_moon = blood_moon;
    world.eclipse = eclipse;
    world.dungeon_x = dungeon_x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    world.dungeon_y = dungeon_y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    world.moon_type = moon_type;
    world.tree_x = tree_x;
    world.tree_style = tree_style;
    world.cave_back_x = cave_back_x;
    world.cave_back_style = cave_back_style;
    world.ice_back_style = ice_back_style;
    world.jungle_back_style = jungle_back_style;
    world.hell_back_style = hell_back_style;
    world.backgrounds = backgrounds;
    world.tree_tops = tree_tops;
    world.num_clouds = num_clouds;
    world.wind = wind;
    world.raining = raining;
    world.max_rain = max_rain;
    world.sandstorm_intended_severity = sandstorm_intended_severity;
    world.ore_tiers = ore_tiers;
    world.sundial_cooldown = sundial_cooldown;
    world.moondial_cooldown = moondial_cooldown;
    world.invasion_type = invasion_type as i8;
    world.flags = flags;
    world.secret_seeds = seeds;
    world.extra_spawn_points = extra_spawn_points;
    Ok(world)
}

/// `WorldFile.LoadWorldTiles` (`WorldFile.cs:2528-...`): column by column, each column split into
/// runs of identical tiles. The list of column runs must add up to exactly `height`.
fn read_tiles(r: &mut PacketReader<'_>, world: &mut World, importance: &[bool]) -> Result<()> {
    // The file's own table wins over ours: a save written by another build may disagree, and the
    // table is what decides whether frame bytes are present.
    let framed = |tile: u16| importance.get(usize::from(tile)).copied().unwrap_or(false);

    let (width, height) = (world.width(), world.height());
    let expected = (width as usize) * (height as usize);
    let mut decoded = 0usize;

    // Column-major, unlike the row-major network sections.
    for x in 0..width {
        let mut y = 0i32;
        while y < height {
            let offset = r.position();
            let (tile, run) =
                read_tile_with(r, &framed).map_err(|source| WldError::Decode { offset, source })?;

            let count = i32::from(run) + 1;
            if y + count > height {
                return Err(WldError::TruncatedTiles {
                    decoded: decoded + count as usize,
                    expected,
                });
            }
            for _ in 0..count {
                world.set_tile(x, y, tile);
                y += 1;
                decoded += 1;
            }
        }
    }

    if decoded != expected {
        return Err(WldError::TruncatedTiles { decoded, expected });
    }
    Ok(())
}

/// `WorldFile.LoadChests` (`WorldFile.cs:2735-2820`). From release 294 each chest stores its own
/// slot count (a 40- or 80-slot chest, or whatever a modded world holds); before that one shared
/// short held it for every chest.
fn read_chests(r: &mut PacketReader<'_>, version: i32) -> Result<Vec<Option<Chest>>> {
    let count = field!(r, i16).max(0);
    let shared_slots = if version < 294 { field!(r, i16) } else { 0 };

    let mut chests = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let x = field!(r, i32);
        let y = field!(r, i32);
        let name = field!(r, string);
        let slots = if version >= 294 {
            field!(r, i32)
        } else {
            i32::from(shared_slots)
        };
        if !(0..=10_000).contains(&slots) {
            return Err(WldError::CountOutOfStep {
                at: r.position(),
                count: i64::from(slots),
            });
        }

        let mut items = Vec::with_capacity(slots as usize);
        for _ in 0..slots {
            let at = r.position();
            let item = ItemStack::read_save(r)
                .map_err(|source| WldError::Decode { offset: at, source })?;
            items.push(item);
        }

        chests.push(Some(Chest {
            x: x as i16,
            y: y as i16,
            name,
            items,
        }));
    }
    Ok(chests)
}

/// `WorldFile.LoadSigns` (`WorldFile.cs:2843-2887`): text, then x and y as 32-bit ints.
fn read_signs(r: &mut PacketReader<'_>) -> Result<Vec<Option<Sign>>> {
    let count = field!(r, i16).max(0);
    let mut signs = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let text = field!(r, string);
        let x = field!(r, i32);
        let y = field!(r, i32);
        signs.push(Some(Sign {
            x: x as i16,
            y: y as i16,
            text,
        }));
    }
    Ok(signs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses a real 1.4.6.2 world when `MAWRUSTIA_TEST_WORLD` points at one, and checks the walk
    /// landed on the section pointers with plausible contents. Ignored by default because it
    /// needs a save this repository does not ship.
    #[test]
    #[ignore = "needs MAWRUSTIA_TEST_WORLD pointing at a real 1.4.6.2 .wld"]
    fn loads_a_real_1462_world() {
        let path = std::env::var_os("MAWRUSTIA_TEST_WORLD")
            .expect("set MAWRUSTIA_TEST_WORLD to a Terraria 1.4.6.2 .wld file");
        let world = load(Path::new(&path)).expect("world should parse");
        assert!(world.width() >= 4200, "width {}", world.width());
        assert!(world.height() >= 1200, "height {}", world.height());
        assert!(!world.name.is_empty());
        let data = world.world_data();
        assert_eq!(data.max_tiles_x, world.width() as i16);
        assert_eq!(data.max_tiles_y, world.height() as i16);
        assert_eq!(data.world_name, world.name);
        // Re-encoding must produce a frame the client can read back identically.
        let frame = data.encode().expect("encode packet 7");
        let decoded = mawrustia_proto::packets::WorldData::decode(&frame[3..]).expect("decode");
        assert_eq!(decoded, data);
    }
}
