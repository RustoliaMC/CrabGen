//! Normal and mesa mineshaft layouts for the stock Overworld.
//! The provider first resolves the grid and frequency test. Each surviving
//! candidate shares the same unshifted network across biome retries.

mod nbt;
mod network;
#[cfg(test)]
mod tests;

use crate::{
    aquifer,
    biomes::{BiomeId, Biomes},
    random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom},
    starts::{self, Choices, base_heights},
    templates::Bounds,
};
use crabgen_data::DataPack;
use crabgen_nbt::Compound;
use network::Network;
use std::collections::BTreeSet;

/// Failure preparing a mineshaft variant or selecting a candidate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required registry entry was unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// An expected configuration field was invalid.
    #[error("invalid mineshaft field {0}")]
    Field(&'static str),
    /// A random draw was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The mesa surface could not be sampled.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// Owner coordinates are outside the playable world.
    #[error("mineshaft query outside the Overworld at {0:?}")]
    Bounds([i32; 2]),
}

impl From<starts::Error> for Error {
    fn from(value: starts::Error) -> Self {
        match value {
            starts::Error::Data(err) => Self::Data(err),
            starts::Error::Field(key) => Self::Field(key),
        }
    }
}

/// Namespaced registry key shared by the normal and mesa variants.
pub const SET: &str = "minecraft:mineshafts";

/// An accepted, vertically adjusted network with no blocks placed.
#[derive(Debug)]
pub struct Start {
    network: Network,
    kind: Kind,
    shift: i32,
    point: [i32; 3],
}

impl Start {
    /// Namespaced structure key of the selected variant.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.kind.id()
    }

    /// Absolute generation point used to choose the variant's noise biome.
    #[must_use]
    pub fn point(&self) -> [i32; 3] {
        self.point
    }

    /// Inclusive X/Y/Z block bounds of the shifted network.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        shifted(self.network.bounds, self.shift)
    }

    /// Materialize the initial NBT pieces in network expansion order.
    #[must_use]
    pub fn children(&self) -> Vec<Compound> {
        self.network.tags(self.kind, self.shift)
    }
}

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Self::Normal => "minecraft:mineshaft",
            Self::Mesa => "minecraft:mineshaft_mesa",
        }
    }
}

/// Immutable, seeded rules for the normal Overworld's two mineshaft variants.
#[derive(Debug)]
pub struct Candidates<'a> {
    seed: i64,
    biomes: &'a Biomes,
    choices: Choices<Variant>,
}

#[derive(Debug)]
struct Variant {
    kind: Kind,
    allowed: BTreeSet<BiomeId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Mesa,
}

impl<'a> Candidates<'a> {
    /// Load the variant settings using the biome table from this cache and seed.
    ///
    /// # Errors
    ///
    /// Rejects missing entries, unknown types, invalid weights and
    /// unresolved biome data.
    pub fn new(data: &DataPack, seed: i64, biomes: &'a Biomes) -> Result<Self, Error> {
        let set = data.worldgen("structure_set", SET)?;
        let mut entries = Vec::new();
        for row in set["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?
        {
            let weight = row["weight"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(Error::Field("weight"))?;
            let name = row["structure"].as_str().ok_or(Error::Field("structure"))?;
            let config = data.worldgen("structure", name)?;
            if config["type"] != "minecraft:mineshaft" {
                return Err(Error::Field("type"));
            }
            let kind = match config["mineshaft_type"].as_str() {
                Some("normal") => Kind::Normal,
                Some("mesa") => Kind::Mesa,
                _ => return Err(Error::Field("mineshaft_type")),
            };
            if name != kind.id() {
                return Err(Error::Field("structure"));
            }
            let tag = config["biomes"].as_str().ok_or(Error::Field("biomes"))?;
            let allowed = starts::biomes(data, tag)?
                .into_iter()
                .map(|id| biomes.id(&id).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
            entries.push((weight, Variant { kind, allowed }));
        }
        Ok(Self {
            seed,
            biomes,
            choices: Choices::new(entries)?,
        })
    }

    /// Try the variants at one chunk already accepted by the placement reducer.
    ///
    /// # Errors
    /// Returns errors for invalid coordinates or draws or a failed mesa height query.
    pub fn select(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::Bounds(chunk));
        }
        // Both attempts build the same unshifted graph from a fresh large
        // feature seed. Reuse that graph, forking its final random state for
        // each height adjustment independently of the weighted retry stream.
        let network = Network::build(self.seed, chunk)?;
        let mut biome = self.biomes.noise_cursor();
        let accepted =
            self.choices
                .try_select(self.seed, chunk, |variant| -> Result<_, Error> {
                    let shift = network.offset(variant.kind, |at| {
                        Ok(base_heights(self.seed, self.biomes, at)?.surface + 1)
                    })?;
                    // The generation point lies on the north edge, halfway across X.
                    let point = [chunk[0] * 16 + 8, 50 + shift, chunk[1] * 16];
                    let sampled = biome(point.map(|n| n.div_euclid(4) * 4));
                    if !variant.allowed.contains(&sampled) {
                        return Ok(None);
                    }
                    Ok(Some((point, variant.kind, shift)))
                })?;
        Ok(accepted.map(|(point, kind, shift)| Start {
            network,
            kind,
            shift,
            point,
        }))
    }
}

impl Network {
    fn offset(
        &self,
        kind: Kind,
        surface: impl FnOnce([i32; 2]) -> Result<i32, Error>,
    ) -> Result<i32, Error> {
        let mut random = self.random.clone();
        let Bounds { min, max } = self.bounds;
        let span = |i: usize| max[i] - min[i] + 1;
        match kind {
            Kind::Normal => {
                // Keep ten blocks below sea level and leave a bottom margin
                // even for networks too tall to have any random headroom.
                let mut top = span(1) - 64 + 1;
                if top < 53 {
                    top += random.next_int_bound(53 - top)?;
                }
                Ok(top - max[1])
            }
            Kind::Mesa => {
                let center = |i: usize| min[i] + span(i) / 2;
                let height = surface([center(0), center(2)])?;
                let target = if height > 63 {
                    63 + random.next_int_bound(height - 63 + 1)?
                } else {
                    63
                };
                Ok(target - center(1))
            }
        }
    }
}

fn shifted(mut bounds: Bounds, offset: i32) -> Bounds {
    bounds.min[1] += offset;
    bounds.max[1] += offset;
    bounds
}
