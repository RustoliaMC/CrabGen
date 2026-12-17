//! Deterministic metadata for a new Java 26.4 world.
//!
//! Construct all requested documents before publishing a save. The server may fall
//! back to a random seed if it cannot read the generation settings.

mod border;
mod options;
mod rules;

pub use border::{BORDERS, WorldBorder};
pub use options::{Difficulty, GameMode, Options};
pub use rules::{GAME_RULES, GameRules, RuleValue};

use super::Metadata;
use crate::{
    CHUNK_SIDE, ChunkPlan,
    profile::{JAVA_26_4, WorldSettings},
};
use crabgen_nbt::{Compound, Document, Tag, TagType};

const ANVIL_FORMAT: i32 = 19_133;
const OVERWORLD: &str = "minecraft:overworld";
const NETHER: &str = "minecraft:the_nether";
const END: &str = "minecraft:the_end";

/// Reasons a new world's metadata could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The metadata schema only covers Java 26.4.
    #[error("Unsupported fresh world settings: {0}")]
    UnsupportedSettings(WorldSettings),
    /// The display name must contain text and fit a Java NBT string.
    #[error("World name must contain non-whitespace text and fit 65,535 modified UTF-8 bytes")]
    InvalidName,
    /// The spawn block must lie inside the supported Overworld.
    #[error("Overworld spawn {0:?} lies outside the supported world bounds")]
    InvalidSpawn([i32; 3]),
    /// The configured border excludes the intended spawn.
    #[error("Overworld spawn {0:?} lies outside the configured border")]
    OutsideBorder([i32; 3]),
    /// Unknown player mode.
    #[error("Expected survival, creative, adventure or spectator")]
    GameMode,
    /// Unknown difficulty.
    #[error("Expected peaceful, easy, normal or hard")]
    Difficulty,
    /// The requested settings conflict with hardcore play.
    #[error("Hardcore requires survival, hard difficulty, cheats disabled and no bonus chest")]
    Hardcore,
    /// An unavailable game rule.
    #[error("Unknown game rule for the standard 26.4 vanilla pack")]
    UnknownRule,
    /// Wrong type for a boolean rule.
    #[error("Game rule {0} requires true or false")]
    Flag(&'static str),
    /// Wrong type or range for an integer rule.
    #[error("Game rule {name} requires an integer from {min} to {max}")]
    Number {
        /// Name without namespace.
        name: &'static str,
        /// Smallest accepted value.
        min: i32,
        /// Largest accepted value.
        max: i32,
    },
    /// Invalid X or Z border center.
    #[error("World border center must be finite and within ±29,999,984 blocks")]
    BorderCenter,
    /// Invalid side length.
    #[error("World border size must be from 1 to 59,999,968 blocks")]
    BorderSize,
    /// Invalid border damage settings.
    #[error("World border damage and safe distance must be finite and nonnegative")]
    BorderDamage,
    /// Invalid border warning settings.
    #[error("World border warning distance and time must be nonnegative")]
    BorderWarning,
}

/// Build the two gzip-ready documents for a new Overworld save.
///
/// `name` is a display name. `spawn` is a block position in `[x, y, z]`
/// order. The caller chooses a safe surface and ensures coverage there.
/// The world starts initialized at tick zero. This function performs no I/O.
///
/// Store `level` at [`super::LEVEL`] and `generation` at
/// [`super::GENERATION`], each using [`crabgen_nbt::encode_gzip`].
///
/// # Errors
///
/// Rejects unsupported settings, a blank or oversized name, or a spawn
/// outside the horizontal world bounds or the build height `-64..320`.
///
/// # Examples
///
/// ```
/// use crabgen_app::{profile::WorldSettings, save::fresh};
///
/// let world = fresh::metadata(WorldSettings::normal(0), "My world", [-12, 80, 42])?;
/// assert_eq!(world.settings.seed, 0);
/// # Ok::<(), fresh::Error>(())
/// ```
pub fn metadata(settings: WorldSettings, name: &str, spawn: [i32; 3]) -> Result<Metadata, Error> {
    metadata_with_options(settings, name, spawn, &Options::default())
}

/// Build the primary world documents for a fresh save with gameplay options.
/// Supply the same options to [`Options::additional_files`] for any requested
/// changes to game rules and borders. No documents are written by this function.
///
/// # Errors
///
/// Rejects invalid options, an invalid name, unsupported settings, and a
/// spawn outside the world bounds or the configured world border.
pub fn metadata_with_options(
    settings: WorldSettings,
    name: &str,
    spawn: [i32; 3],
    options: &Options,
) -> Result<Metadata, Error> {
    options.validate()?;
    if settings.version != JAVA_26_4 {
        return Err(Error::UnsupportedSettings(settings));
    }
    if !valid_name(name) {
        return Err(Error::InvalidName);
    }
    let [x, y, z] = spawn;
    let sections = settings.version.overworld_sections();
    let heights = i64::from(sections.start) * CHUNK_SIDE..i64::from(sections.end) * CHUNK_SIDE;
    if !heights.contains(&i64::from(y)) || ChunkPlan::square(1, x, z).is_err() {
        return Err(Error::InvalidSpawn(spawn));
    }
    if options
        .border
        .is_some_and(|border| !border.contains([x, z]))
    {
        return Err(Error::OutsideBorder(spawn));
    }
    Ok(Metadata {
        settings,
        level: level(name, spawn, options),
        generation: generation(settings, options.bonus_chest),
    })
}

pub(crate) fn valid_name(name: &str) -> bool {
    let limit = usize::from(u16::MAX);
    if name.len() > limit || name.trim().is_empty() {
        return false;
    }
    // Java modified UTF-8 represents NUL as two bytes and each UTF-16
    // surrogate separately. The UTF-8 byte length is only a lower bound.
    name.encode_utf16()
        .map(|unit| match unit {
            1..=127 => 1,
            0..=0x7ff => 2,
            _ => 3,
        })
        .sum::<usize>()
        <= limit
}

fn compound<const N: usize>(entries: [(&str, Tag); N]) -> Tag {
    Tag::Compound(Compound::from(
        entries.map(|(key, tag)| (key.to_owned(), tag)),
    ))
}

fn text(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

fn level(name: &str, spawn: [i32; 3], options: &Options) -> Document {
    let version = JAVA_26_4.data_version();
    let release = compound([
        ("Id", Tag::Int(version)),
        ("Name", text(JAVA_26_4.name())),
        ("Series", text("main")),
        ("Snapshot", Tag::Byte(0)),
    ]);
    let difficulty = compound([
        ("difficulty", Tag::String(options.difficulty.to_string())),
        ("hardcore", Tag::Byte(i8::from(options.hardcore))),
        ("locked", Tag::Byte(0)),
    ]);
    let disabled = vec![
        text("minecart_improvements"),
        text("redstone_experiments"),
        text("trade_rebalance"),
    ];
    let packs = compound([
        ("Enabled", Tag::List(TagType::String, vec![text("vanilla")])),
        ("Disabled", Tag::List(TagType::String, disabled)),
    ]);
    let position = compound([
        ("dimension", text(OVERWORLD)),
        ("pos", Tag::IntArray(spawn.to_vec())),
        ("pitch", Tag::Float(0.0)),
        ("yaw", Tag::Float(0.0)),
    ]);
    let data = compound([
        ("DataVersion", Tag::Int(version)),
        ("Version", release),
        ("version", Tag::Int(ANVIL_FORMAT)),
        (
            "version_history",
            Tag::List(TagType::Int, vec![Tag::Int(version)]),
        ),
        ("DataPacks", packs),
        ("LevelName", text(name)),
        ("GameType", Tag::Int(options.mode.id())),
        ("difficulty_settings", difficulty),
        ("allowCommands", Tag::Byte(i8::from(options.cheats))),
        ("WasModded", Tag::Byte(0)),
        ("ServerBrands", Tag::List(TagType::String, Vec::new())),
        ("LastPlayed", Tag::Long(0)),
        ("Time", Tag::Long(0)),
        // Skip first-boot spawn search so the explicit block is retained.
        ("initialized", Tag::Byte(1)),
        ("spawn", position),
    ]);
    Document {
        name: String::new(),
        root: Compound::from([("Data".into(), data)]),
    }
}

fn dimension(kind: &str, settings: &str, biomes: Tag) -> Tag {
    let generator = compound([
        ("type", text("minecraft:noise")),
        ("settings", text(settings)),
        ("biome_source", biomes),
    ]);
    compound([("type", text(kind)), ("generator", generator)])
}

fn multi_noise(preset: &str) -> Tag {
    compound([
        ("type", text("minecraft:multi_noise")),
        ("preset", text(preset)),
    ])
}

fn generation(settings: WorldSettings, bonus_chest: bool) -> Document {
    // The Nether and End dimension types differ from their noise settings IDs.
    let nether = "minecraft:nether";
    let overworld = match settings.preset.noise() {
        Some(noise) => dimension(OVERWORLD, noise.settings(), multi_noise(OVERWORLD)),
        None => compound([
            ("type", text(OVERWORLD)),
            (
                "generator",
                Tag::Compound(crabgen_java_26_4::flat::generator()),
            ),
        ]),
    };
    let dimensions = compound([
        (OVERWORLD, overworld),
        (NETHER, dimension(NETHER, nether, multi_noise(nether))),
        (
            END,
            dimension(END, "minecraft:end", compound([("type", text(END))])),
        ),
    ]);
    let data = compound([
        ("seed", Tag::Long(settings.seed)),
        (
            "generate_structures",
            Tag::Byte(i8::from(settings.structures)),
        ),
        ("bonus_chest", Tag::Byte(i8::from(bonus_chest))),
        ("dimensions", dimensions),
    ]);
    Document {
        name: String::new(),
        root: Compound::from([
            (
                "DataVersion".into(),
                Tag::Int(settings.version.data_version()),
            ),
            ("data".into(), data),
        ]),
    }
}

#[cfg(test)]
mod tests;
