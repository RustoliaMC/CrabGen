//! Deterministic metadata for a new Java 26.4 world.
//!
//! Construct both documents before publishing a save. The server may fall
//! back to a random seed if it cannot read the generation settings.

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
/// use crabgen::{profile::WorldSettings, save::fresh};
///
/// let world = fresh::metadata(WorldSettings::normal(0), "My world", [-12, 80, 42])?;
/// assert_eq!(world.settings.seed, 0);
/// # Ok::<(), fresh::Error>(())
/// ```
pub fn metadata(settings: WorldSettings, name: &str, spawn: [i32; 3]) -> Result<Metadata, Error> {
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
    Ok(Metadata {
        settings,
        level: level(name, spawn),
        generation: generation(settings),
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

fn level(name: &str, spawn: [i32; 3]) -> Document {
    let version = JAVA_26_4.data_version();
    let release = compound([
        ("Id", Tag::Int(version)),
        ("Name", text(JAVA_26_4.name())),
        ("Series", text("main")),
        ("Snapshot", Tag::Byte(0)),
    ]);
    let difficulty = compound([
        ("difficulty", text("easy")),
        ("hardcore", Tag::Byte(0)),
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
        ("GameType", Tag::Int(0)),
        ("difficulty_settings", difficulty),
        ("allowCommands", Tag::Byte(0)),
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

fn generation(settings: WorldSettings) -> Document {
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
        ("bonus_chest", Tag::Byte(0)),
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
