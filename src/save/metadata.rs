//! Bounded reads of stopped vanilla 26.4 world metadata.

use super::SaveError;
use crate::profile::{Dimension, JAVA_26_4, Preset, WorldSettings};
use crabgen_nbt::{Compound, Document, Limits, Tag, decode_gzip};
use std::{fs::File, io::Read, path::Path};

/// Location of the primary world metadata file.
pub const LEVEL: &str = "level.dat";
/// Location of vanilla 26.4 generation settings.
pub const GENERATION: &str = "data/minecraft/world_gen_settings.dat";

/// A read-only snapshot of the two metadata documents relevant to the pilot.
#[derive(Debug)]
pub struct Metadata {
    /// Parsed and validated world inputs.
    pub settings: WorldSettings,
    /// Complete level metadata, including unrecognized fields.
    pub level: Document,
    /// Complete generation settings, including unrecognized fields.
    pub generation: Document,
}

pub(crate) fn read(path: &Path) -> Result<Document, SaveError> {
    let limits = Limits::default();
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take(limits.max_compressed_bytes as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|source| SaveError::Io {
            path: path.to_owned(),
            source,
        })?;
    decode_gzip(&bytes, limits).map_err(|source| SaveError::Metadata {
        path: path.to_owned(),
        source,
    })
}

fn compound<'a>(data: &'a Compound, key: &'static str) -> Result<&'a Compound, SaveError> {
    data.get(key)
        .and_then(Tag::as_compound)
        .ok_or(SaveError::Field(key))
}

fn version(data: &Compound, key: &'static str) -> Result<(), SaveError> {
    let value = data
        .get(key)
        .and_then(Tag::as_int)
        .ok_or(SaveError::Field(key))?;
    Ok(JAVA_26_4.check_data_version(value)?)
}

fn check_text(data: &Compound, key: &'static str, expected: &str) -> Result<(), SaveError> {
    if data.get(key).and_then(Tag::as_str) != Some(expected) {
        return Err(SaveError::Field(key));
    }
    Ok(())
}

fn validate_level(root: &Compound) -> Result<(), SaveError> {
    let data = compound(root, "Data")?;
    version(data, "DataVersion")?;
    let release = compound(data, "Version")?;
    version(release, "Id")?;
    check_text(release, "Name", JAVA_26_4.name())?;
    let packs = compound(data, "DataPacks")?;
    if !matches!(packs.get("Enabled").and_then(Tag::as_list), Some([Tag::String(id)]) if id == "vanilla")
    {
        return Err(SaveError::Field("DataPacks.Enabled"));
    }
    Ok(())
}

fn parse_settings(root: &Compound) -> Result<WorldSettings, SaveError> {
    version(root, "DataVersion")?;
    let data = compound(root, "data")?;
    let seed = data
        .get("seed")
        .and_then(Tag::as_long)
        .ok_or(SaveError::Field("seed"))?;
    let structures = match data.get("generate_structures") {
        Some(Tag::Byte(0)) => false,
        Some(Tag::Byte(1)) => true,
        _ => return Err(SaveError::Field("generate_structures")),
    };
    let dimensions = compound(data, "dimensions")?;
    let overworld = compound(dimensions, "minecraft:overworld")?;
    check_text(overworld, "type", "minecraft:overworld")?;
    let generator = compound(overworld, "generator")?;
    let preset = if generator.get("type").and_then(Tag::as_str) == Some("minecraft:flat") {
        if !crabgen_java_26_4::flat::matches_generator(generator) {
            return Err(SaveError::Field("settings"));
        }
        Preset::Superflat
    } else {
        check_text(generator, "type", "minecraft:noise")?;
        let biomes = compound(generator, "biome_source")?;
        check_text(biomes, "type", "minecraft:multi_noise")?;
        check_text(biomes, "preset", "minecraft:overworld")?;
        generator
            .get("settings")
            .and_then(Tag::as_str)
            .and_then(crabgen_java_26_4::density::NoisePreset::from_settings)
            .ok_or(SaveError::Field("settings"))?
            .into()
    };
    Ok(WorldSettings {
        preset,
        structures,
        ..WorldSettings::normal(seed)
    })
}

pub(crate) fn check_dimension(metadata: &Metadata, dimension: Dimension) -> Result<(), SaveError> {
    let (id, key) = match dimension {
        Dimension::Overworld => return Ok(()), // Already validated by parse_settings.
        Dimension::Nether => ("minecraft:the_nether", "minecraft:nether"),
        Dimension::End => ("minecraft:the_end", "minecraft:end"),
    };
    let data = compound(&metadata.generation.root, "data")?;
    let world = compound(compound(data, "dimensions")?, id)?;
    check_text(world, "type", id)?;
    let generator = compound(world, "generator")?;
    check_text(generator, "type", "minecraft:noise")?;
    check_text(generator, "settings", key)?;
    let biomes = compound(generator, "biome_source")?;
    if dimension == Dimension::Nether {
        check_text(biomes, "type", "minecraft:multi_noise")?;
        check_text(biomes, "preset", key)
    } else {
        check_text(biomes, "type", id)
    }
}

/// Read vanilla 26.4 metadata without creating or editing files.
///
/// The reader supports four stock Overworld presets and built-in vanilla
/// data pack. This operation does not acquire a writer lock. Use a stopped save.
///
/// # Errors
///
/// Fails on missing, malformed, over-budget or unsupported metadata.
pub fn inspect(root: &Path) -> Result<Metadata, SaveError> {
    let level = read(&root.join(LEVEL))?;
    validate_level(&level.root)?;
    let generation = read(&root.join(GENERATION))?;
    let settings = parse_settings(&generation.root)?;
    Ok(Metadata {
        settings,
        level,
        generation,
    })
}
