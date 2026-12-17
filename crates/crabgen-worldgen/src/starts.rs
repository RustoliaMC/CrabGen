//! Common queries for pre-placement Overworld structure starts.
//! Providers select structure types, variants, placement tests and biome IDs.

mod choice;
pub use choice::Choices;

use crate::{
    aquifer::{self, Aquifer, Substance},
    biomes::Biomes,
};
use crabgen_data::DataPack;
use std::collections::BTreeSet;

/// A structure set or biome selector could not be resolved.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A registry member is missing or could not be decoded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The named setting has an unsupported value.
    #[error("invalid structure start setting {0}")]
    Field(&'static str),
}

/// Resolve a namespaced biome key or nested `#minecraft:` biome tag.
/// Expansion deduplicates names and visits each tag at most once.
///
/// # Errors
/// Reports missing or malformed tag entries.
pub fn biomes(data: &DataPack, root: &str) -> Result<BTreeSet<String>, Error> {
    let mut pending = vec![root.to_owned()];
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    while let Some(entry) = pending.pop() {
        if let Some(tag) = entry.strip_prefix("#minecraft:") {
            if !seen.insert(tag.to_owned()) {
                continue;
            }
            let path = format!("data/minecraft/tags/worldgen/biome/{tag}.json");
            let members = data.json(&path)?;
            let values = members["values"].as_array().ok_or(Error::Field("values"))?;
            for value in values {
                pending.push(value.as_str().ok_or(Error::Field("biomes"))?.to_owned());
            }
        } else if entry.starts_with("minecraft:") {
            names.insert(entry);
        } else {
            return Err(Error::Field("biomes"));
        }
    }
    Ok(names)
}

/// Highest occupied absolute Y values in a base column. Empty layers use −65.
#[derive(Debug, PartialEq, Eq)]
pub struct Heights {
    /// Highest solid or fluid block.
    pub surface: i32,
    /// Highest solid block, ignoring fluids.
    pub floor: i32,
}

/// Sample an absolute block column before carvers, surfaces and structure density.
/// Use the seed bound to the supplied biome router.
///
/// # Errors
/// Returns an aquifer error for coordinates outside the Overworld or invalid samples.
pub fn base_heights(
    seed: i64,
    biomes: &Biomes,
    [x, z]: [i32; 2],
) -> Result<Heights, aquifer::Error> {
    // NoiseBasedChunkGenerator.getBaseColumn uses a 1×384×1 density
    // volume with no structure influence, carvers or surface materials.
    let sampler = biomes.router().volume_sampler();
    let mut fluids = Aquifer::new(seed, [x >> 4, z >> 4], &sampler)?;
    classify_column(|y| {
        let at = [x, y, z];
        Ok(fluids.sample(at, sampler.density(at))?.0)
    })
}

fn classify_column(
    mut sample: impl FnMut(i32) -> Result<Substance, aquifer::Error>,
) -> Result<Heights, aquifer::Error> {
    let mut surface = None;
    for y in (-64..=319).rev() {
        match sample(y)? {
            Substance::Air => {}
            Substance::Solid => {
                return Ok(Heights {
                    surface: surface.unwrap_or(y),
                    floor: y,
                });
            }
            Substance::Water | Substance::Lava => {
                surface.get_or_insert(y);
            }
        }
    }
    Ok(Heights {
        surface: surface.unwrap_or(-65),
        floor: -65,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_occupied_heights_distinguish_fluids_from_solid() {
        for fluid in [Substance::Lava, Substance::Water] {
            let heights = classify_column(|y| {
                Ok(match y {
                    62 => fluid,
                    -7 => Substance::Solid,
                    _ => Substance::Air,
                })
            })
            .unwrap();
            assert_eq!(
                heights,
                Heights {
                    surface: 62,
                    floor: -7
                }
            );
        }
        for (block, surface, floor) in [
            (Substance::Air, -65, -65),
            (Substance::Water, 319, -65),
            (Substance::Solid, 319, 319),
        ] {
            assert_eq!(
                classify_column(|_| Ok(block)).unwrap(),
                Heights { surface, floor }
            );
        }
    }
}
