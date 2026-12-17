//! Resolve each ring's 112-block biome search at most once for this seed.

use super::{Error, Terrain};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    biomes::{BiomeId, Biomes},
    random::InvalidBound,
    starts,
    stronghold::{self, Generated, Origin},
};
use std::{collections::BTreeSet, sync::OnceLock};

pub(super) const SET: &str = "minecraft:strongholds";
pub(super) const ID: &str = "minecraft:stronghold";

#[derive(Debug)]
pub(super) struct Strongholds<'a> {
    seed: i64,
    biomes: &'a Biomes,
    preferred: BTreeSet<BiomeId>,
    eligible: BTreeSet<BiomeId>,
    searches: Vec<Search>,
}

#[derive(Debug)]
struct Search {
    origin: Origin,
    accepted: OnceLock<Result<Option<[i32; 2]>, InvalidBound>>,
}

impl<'a> Strongholds<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", SET)?;
        let placement = &descriptor["placement"];
        let rule = data.worldgen("structure", ID)?;
        if placement["type"] != "minecraft:concentric_rings"
            || placement["salt"] != 0
            || descriptor["structures"]
                .as_array()
                .is_none_or(|a| a.len() != 1)
            || descriptor["structures"][0]["structure"] != ID
            || descriptor["structures"][0]["weight"] != 1
            || rule["type"] != ID
            || rule["terrain_adaptation"] != "bury"
        {
            return Err(Error::Field("strongholds"));
        }
        let biomes = terrain.biomes();
        let resolve = |name: Option<&str>| -> Result<BTreeSet<BiomeId>, Error> {
            starts::biomes(data, name.ok_or(Error::Field("biomes"))?)?
                .into_iter()
                .map(|key| biomes.id(&key).ok_or(Error::Field("biome")))
                .collect()
        };
        let value = |key: &'static str| {
            placement[key]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(Error::Field(key))
        };
        let seed = terrain.seed();
        let searches =
            stronghold::origins(seed, value("distance")?, value("spread")?, value("count")?)?
                .into_iter()
                .map(|origin| Search {
                    origin,
                    accepted: OnceLock::new(),
                })
                .collect();
        Ok(Self {
            seed,
            biomes,
            preferred: resolve(placement["preferred_biomes"].as_str())?,
            eligible: resolve(rule["biomes"].as_str())?,
            searches,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        for search in &self.searches {
            if !search.origin.near(chunk) {
                continue;
            }
            let owner = *search.accepted.get_or_init(|| {
                let mut resolve = self.biomes.noise_cursor();
                let [x, z] = search
                    .origin
                    .relocate(|at| self.preferred.contains(&resolve(at)))?;
                let id = self.biomes.noise_cursor()([x * 16, 0, z * 16]);
                Ok(self.eligible.contains(&id).then_some([x, z]))
            });
            if owner? == Some(chunk) {
                return Ok(Some(Generated::generate(self.seed, chunk, -64, 63)?));
            }
        }
        Ok(None)
    }
}
