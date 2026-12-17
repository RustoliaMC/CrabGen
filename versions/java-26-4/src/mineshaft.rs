//! Normal and mesa mineshaft starts before block placement.
//!
//! [`Mineshafts::in_chunk`] returns the same [`Generated`] representation as
//! the other piece builders. Pass successful starts to [`crate::pieces::structures`]
//! together with the other families in the target's eight-chunk halo.

mod nbt;
mod network;
#[cfg(test)]
mod tests;

pub use crate::starts::Error;
use crate::{
    biomes::{BiomeId, Biomes},
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts::{base_heights, choice::Choices},
    templates::Bounds,
};
use crabgen_data::DataPack;
use crabgen_worldgen::random::{LegacyRandom, RandomSource, WorldgenRandom};
use network::Network;
use std::collections::BTreeSet;

const SET: &str = "minecraft:mineshafts";

/// Immutable, seeded rules for the normal Overworld's two mineshaft variants.
#[derive(Debug)]
pub struct Mineshafts<'a> {
    seed: i64,
    biomes: &'a Biomes,
    placement: &'a RandomSpread,
    choices: Choices<Variant>,
}

#[derive(Debug)]
struct Variant {
    name: String,
    kind: Kind,
    allowed: BTreeSet<BiomeId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Mesa,
}

impl<'a> Mineshafts<'a> {
    /// Prepare from a verified normal Overworld cache, the corresponding
    /// placement rules and a biome table initialized with this seed.
    ///
    /// # Errors
    ///
    /// Rejects missing entries, unknown types, invalid weights and
    /// unresolved biome or placement data.
    pub fn overworld(
        data: &DataPack,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        let placement = placements.get(SET).ok_or(Error::Field("mineshafts"))?;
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
            let tag = config["biomes"].as_str().ok_or(Error::Field("biomes"))?;
            let allowed = placement::biomes(data, tag)?
                .into_iter()
                .map(|id| biomes.id(&id).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
            entries.push((
                weight,
                Variant {
                    name: name.into(),
                    kind,
                    allowed,
                },
            ));
        }
        Ok(Self {
            seed,
            biomes,
            placement,
            choices: Choices::new(entries)?,
        })
    }

    /// Test an absolute chunk position and build the accepted start if any.
    /// A successful placement can still fail both biome checks.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-world chunks, invalid placement or random
    /// draws and failed surface queries at the center of a mesa network.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        Ok(self.select(chunk)?.map(|(_, start)| start))
    }

    fn select(&self, chunk: [i32; 2]) -> Result<Option<([i32; 3], Generated)>, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::Bounds(chunk));
        }
        if !self.placement.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        // Both attempts build the same unshifted graph from a fresh large
        // feature seed. Reuse that graph, forking its final random state for
        // each height adjustment independently of the weighted retry stream.
        let network = Network::build(self.seed, chunk)?;
        let mut biome = self.biomes.noise_cursor();
        self.choices.select(self.seed, chunk, |variant| {
            let shift = network.offset(variant.kind, |at| {
                Ok(base_heights(self.seed, self.biomes, at)?.surface + 1)
            })?;
            // The generation point lies on the north edge, halfway across X.
            let point = [chunk[0] * 16 + 8, 50 + shift, chunk[1] * 16];
            let sampled = biome(point.map(|n| n.div_euclid(4) * 4));
            if !variant.allowed.contains(&sampled) {
                return Ok(None);
            }
            let start = Generated::new(
                chunk,
                variant.name.clone(),
                shifted(network.bounds, shift),
                network.tags(variant.kind, shift),
            );
            Ok(Some((point, start)))
        })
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
