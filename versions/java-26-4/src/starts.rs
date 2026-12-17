//! Normal Overworld structure choice and generation points for the seven
//! center-height sets in [`SUPPORTED_SETS`]. This stage emits no pieces or NBT.

pub(crate) mod choice;
#[cfg(test)]
mod tests;

use crate::{
    aquifer::{self, Aquifer, Substance},
    biomes::{BiomeId, Biomes},
    placement::{self, Placements, RandomSpread},
};
use choice::Choices;
use crabgen_data::DataPack;
use crabgen_worldgen::random::InvalidBound;
use serde_json::Value;
use std::collections::BTreeSet;

/// Namespaced stock sets whose start conditions are implemented, in output order.
pub const SUPPORTED_SETS: [&str; 7] = [
    "minecraft:buried_treasures",
    "minecraft:desert_pyramids",
    "minecraft:igloos",
    "minecraft:jungle_temples",
    "minecraft:ocean_ruins",
    "minecraft:shipwrecks",
    "minecraft:swamp_huts",
];

/// A start rule could not be prepared or evaluated.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Missing or unreadable registry entry.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A stock placement or biome tag could not be resolved.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// A required field was absent or invalid for a supported set.
    #[error("invalid 26.4 structure parameter {0}")]
    Field(&'static str),
    /// An invalid bound was supplied to the weighted choice generator.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The base terrain column could not be classified.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// Horizontal chunk coordinates outside the normal world limits.
    #[error("structure query outside the Overworld: {0:?}")]
    Bounds([i32; 2]),
}

/// A successful start decision, before any structure piece is constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// Namespaced structure set.
    pub set: String,
    /// Namespaced winning structure.
    pub structure: String,
    /// Absolute X, Y and Z of the generation point used for the biome check.
    /// A piece's origin or eventual block position may be different.
    pub position: [i32; 3],
}

/// Seeded, read-only start rules. All query state is local to the caller.
#[derive(Debug)]
pub struct Starts<'a> {
    seed: i64,
    biomes: &'a Biomes,
    sets: Vec<Set<'a>>,
}

#[derive(Debug)]
struct Set<'a> {
    placement: &'a RandomSpread,
    choices: Choices<Entry>,
}

#[derive(Debug)]
struct Entry {
    id: String,
    biomes: BTreeSet<BiomeId>,
    rule: Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    OceanFloor,
    Surface,
    Temple { width: i32, depth: i32 },
}

impl<'a> Starts<'a> {
    /// Prepare [`SUPPORTED_SETS`] from the same verified cache and seed used
    /// to create the input placement and biome tables.
    ///
    /// # Errors
    ///
    /// Returns an error for absent sets, invalid weights, unknown rule types,
    /// missing biome tags or unreadable registry entries.
    pub fn overworld(
        data: &DataPack,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        let mut sets = Vec::with_capacity(SUPPORTED_SETS.len());
        for id in SUPPORTED_SETS {
            let placement = placements.get(id).ok_or(Error::Field("structure_set"))?;
            let set = data.worldgen("structure_set", id)?;
            let entries = set["structures"]
                .as_array()
                .ok_or(Error::Field("structures"))?;
            let mut weighted = Vec::with_capacity(entries.len());
            for entry in entries {
                let weight = entry["weight"]
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or(Error::Field("weight"))?;
                let id = text(entry, "structure")?;
                let config = data.worldgen("structure", id)?;
                let names = placement::biomes(data, text(&config, "biomes")?)?;
                let allowed = names
                    .into_iter()
                    .map(|name| biomes.id(&name).ok_or(Error::Field("biomes")))
                    .collect::<Result<_, _>>()?;
                weighted.push((
                    weight,
                    Entry {
                        id: id.to_owned(),
                        biomes: allowed,
                        rule: Rule::load(&config)?,
                    },
                ));
            }
            sets.push(Set {
                placement,
                choices: Choices::new(weighted)?,
            });
        }
        Ok(Self { seed, biomes, sets })
    }

    /// Return starts in [`SUPPORTED_SETS`] order for an absolute X, Z chunk.
    /// Other sets are outside the scope of this query. A placement candidate
    /// alone does not imply a start.
    ///
    /// # Errors
    ///
    /// Rejects out-of-bounds chunks, invalid placement or random queries and
    /// failed terrain samples, including temple corners beyond the world limit.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Start>, Error> {
        if chunk.iter().any(|v| !(-1_875_000..1_875_000).contains(v)) {
            return Err(Error::Bounds(chunk));
        }
        let mut starts = Vec::new();
        for set in &self.sets {
            if !set.placement.accepts(self.seed, chunk)? {
                continue;
            }
            // Keep climate tie state through retries of the same set. Start
            // each independent search without state from another worker.
            let mut biome = self.biomes.noise_cursor();
            let selected = set.choices.select(self.seed, chunk, |entry| {
                let anchor = self.anchor(chunk, entry, &mut biome)?;
                Ok(anchor.map(|position| Start {
                    set: set.placement.id().to_owned(),
                    structure: entry.id.clone(),
                    position,
                }))
            })?;
            if let Some(start) = selected {
                starts.push(start);
            }
        }
        Ok(starts)
    }

    fn anchor(
        &self,
        chunk: [i32; 2],
        entry: &Entry,
        biome: &mut impl FnMut([i32; 3]) -> BiomeId,
    ) -> Result<Option<[i32; 3]>, Error> {
        let [x, z] = chunk.map(|c| c * 16 + 8);
        let mut matches = |y| entry.biomes.contains(&biome([x, y, z]));
        // GenerationContext tests quarts spanning minY-1 through maxY.
        // Do this before preparing any base columns, even for temples.
        if !(-17..=79).any(|q| matches(q * 4)) {
            return Ok(None);
        }
        if let Rule::Temple { width, depth } = entry.rule {
            let dry = high_enough(chunk, width, depth, |at| Ok(self.heights(at)?.surface))?;
            if !dry {
                return Ok(None);
            }
        }
        let heights = self.heights([x, z])?;
        let y = match entry.rule {
            Rule::OceanFloor => heights.floor,
            Rule::Surface | Rule::Temple { .. } => heights.surface,
        };
        Ok(matches(y.div_euclid(4) * 4).then_some([x, y, z]))
    }

    fn heights(&self, at: [i32; 2]) -> Result<Heights, Error> {
        base_heights(self.seed, self.biomes, at)
    }
}

pub(crate) fn base_heights(seed: i64, biomes: &Biomes, [x, z]: [i32; 2]) -> Result<Heights, Error> {
    // NoiseBasedChunkGenerator.getBaseColumn uses a 1×384×1 density
    // volume with no structure influence, carvers or surface materials.
    let sampler = biomes.router().volume_sampler();
    let mut fluids = Aquifer::new(seed, [x >> 4, z >> 4], &sampler)?;
    classify_column(|y| {
        let at = [x, y, z];
        Ok(fluids.sample(at, sampler.density(at))?.0)
    })
}

impl Rule {
    fn load(config: &Value) -> Result<Self, Error> {
        match text(config, "type")? {
            "minecraft:buried_treasure" | "minecraft:ocean_ruin" => Ok(Self::OceanFloor),
            "minecraft:igloo" | "minecraft:swamp_hut" => Ok(Self::Surface),
            "minecraft:shipwreck" => match config["is_beached"].as_bool() {
                Some(true) => Ok(Self::Surface),
                Some(false) => Ok(Self::OceanFloor),
                None => Err(Error::Field("is_beached")),
            },
            "minecraft:desert_pyramid" => Ok(Self::Temple {
                width: 21,
                depth: 21,
            }),
            "minecraft:jungle_temple" => Ok(Self::Temple {
                width: 12,
                depth: 15,
            }),
            _ => Err(Error::Field("type")),
        }
    }
}

fn text<'a>(value: &'a Value, key: &'static str) -> Result<&'a str, Error> {
    value[key].as_str().ok_or(Error::Field(key))
}

// SinglePieceStructure tests offsets equal to the full dimensions, even when
// this reaches another chunk. The threshold is inclusive at sea level.
fn high_enough(
    [cx, cz]: [i32; 2],
    width: i32,
    depth: i32,
    mut surface: impl FnMut([i32; 2]) -> Result<i32, Error>,
) -> Result<bool, Error> {
    for dx in [0, width] {
        for dz in [0, depth] {
            if surface([cx * 16 + dx, cz * 16 + dz])? < 63 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Heights {
    pub(crate) surface: i32,
    floor: i32,
}

fn classify_column(
    mut sample: impl FnMut(i32) -> Result<Substance, Error>,
) -> Result<Heights, Error> {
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
