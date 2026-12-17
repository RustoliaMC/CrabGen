//! Fresh 26.4 partial chunk records.
//!
//! [`structure_starts`] and [`noise_biomes`] cover early dependencies in all
//! three dimensions. [`terrain()`] covers an isolated normal Overworld trial
//! without structures or neighbor writes. No encoder promotes a chunk.

mod early;

pub use early::{noise_biomes, structure_starts};

use super::terrain;
use crate::{
    palette::{self, State},
    profile::{JAVA_26_4, WorldSettings},
};
use crabgen_nbt::{Compound, Document, Tag, TagType};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// An unsupported profile or an invalid pre-decoration checkpoint.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Only fresh normal 26.4 worlds without structures are supported.
    #[error("unsupported terrain checkpoint settings: {0}")]
    Settings(WorldSettings),
    /// Invalid block volume, biome volume, heights or update flags.
    #[error(transparent)]
    Terrain(#[from] terrain::Error),
    /// Every section requires a separate 4×4×4 pre-zoom biome palette.
    #[error("wrong noise biome section count for dimension: {0}")]
    NoiseSections(usize),
    /// The pre-zoom resolver could not supply a registry name.
    #[error("unknown noise biome in section Y={y} at quart cell {cell}")]
    NoiseBiome {
        /// Absolute section height.
        y: i8,
        /// Index in storage order, X fastest.
        cell: usize,
    },
    /// A required structure, section or height field has the wrong shape.
    #[error("unexpected terrain field {0}")]
    Field(&'static str),
}

/// Build a `minecraft:terrain` record in memory without writing a save.
///
/// Supply the carved terrain, matching heights and postprocessing flags
/// before any features or neighboring writes. Each of the 24 noise biome
/// sections contains 64 pre-zoom registry IDs in X, Z, Y order, X fastest,
/// starting at section Y = −4. Both biome arrays use the same registry.
/// The caller is responsible for generation accuracy and stage provenance.
/// This record cannot be counted as a finished chunk.
///
/// # Errors
///
/// Rejects incompatible settings, malformed terrain fields, missing
/// sections or IDs unresolved by the supplied registry lookups.
pub fn terrain<'a, B: Copy + Ord, M: Copy + Ord>(
    settings: WorldSettings,
    input: terrain::Input<'_, B, M>,
    noise_biomes: &[[M; 64]],
    block_lookup: impl FnMut(B) -> Option<State>,
    mut biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Document, Error> {
    let expected = WorldSettings {
        structures: false,
        ..WorldSettings::normal(settings.seed)
    };
    if settings != expected {
        return Err(Error::Settings(settings));
    }
    let range = JAVA_26_4.overworld_sections();
    if noise_biomes.len() != range.len() {
        return Err(Error::NoiseSections(noise_biomes.len()));
    }
    let mut root = terrain::encode(input, block_lookup, &mut biome_lookup)?;
    let Some(Tag::List(TagType::Compound, sections)) = root.get_mut("sections") else {
        return Err(Error::Field("sections"));
    };
    if sections.len() != range.len() {
        return Err(Error::Field("sections"));
    }
    for ((section, quarts), y) in sections.iter_mut().zip(noise_biomes).zip(range) {
        let Tag::Compound(section) = section else {
            return Err(Error::Field("sections"));
        };
        section.insert(
            "noise_biomes".into(),
            noise_palette(y, quarts, &mut biome_lookup)?,
        );
    }

    // Vanilla snapshots both maps immediately after terrain. Decoration
    // subsequently updates the live maps but leaves these snapshots alone.
    let Some(Tag::Compound(maps)) = root.get_mut("Heightmaps") else {
        return Err(Error::Field("Heightmaps"));
    };
    maps.insert(
        "WORLD_SURFACE_WG".into(),
        Tag::LongArray(input.heightmaps.world_surface.to_vec()),
    );
    maps.insert(
        "OCEAN_FLOOR_WG".into(),
        Tag::LongArray(input.heightmaps.ocean_floor.to_vec()),
    );

    let structures = Compound::from([
        ("starts".into(), Tag::Compound(Compound::new())),
        ("References".into(), Tag::Compound(Compound::new())),
    ]);
    root.insert("structures".into(), Tag::Compound(structures));
    root.insert("status".into(), Tag::String("minecraft:terrain".into()));
    root.insert("LastUpdate".into(), Tag::Long(0));
    root.insert("InhabitedTime".into(), Tag::Long(0));
    for key in ["entities", "block_entities", "fluid_ticks", "block_ticks"] {
        root.insert(key.into(), Tag::List(TagType::End, Vec::new()));
    }
    Ok(Document {
        name: String::new(),
        root,
    })
}

pub(crate) fn noise_palette<'a, M: Copy + Ord>(
    y: i8,
    quarts: &[M; 64],
    lookup: &mut impl FnMut(M) -> Option<&'a str>,
) -> Result<Tag, Error> {
    let mut ids = BTreeMap::new();
    let mut entries = Vec::new();
    let mut indices = [0_u16; 64];
    for (cell, &id) in quarts.iter().enumerate() {
        let index = if let Some(index) = ids.get(&id) {
            *index
        } else {
            let name = lookup(id)
                .filter(|s| !s.is_empty())
                .ok_or(Error::NoiseBiome { y, cell })?;
            let index = u16::try_from(entries.len()).map_err(|_| Error::Field("noise_biomes"))?;
            entries.push(Tag::String(name.to_owned()));
            ids.insert(id, index);
            index
        };
        indices[cell] = index;
    }
    let bits = (entries.len() - 1).bit_width();
    let mut fields = Compound::from([("palette".into(), Tag::List(TagType::String, entries))]);
    if bits > 0 {
        fields.insert("data".into(), Tag::LongArray(palette::pack(&indices, bits)));
    }
    Ok(Tag::Compound(fields))
}
