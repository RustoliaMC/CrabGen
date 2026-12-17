//! A monument needs both the center biome and an ocean or river neighborhood.

use super::{Error, Terrain, grid};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    biomes::{BiomeId, Biomes},
    monument::{Building, Site},
    placement::Grid,
    random::{LegacyRandom, WorldgenRandom},
    starts,
};
use std::collections::BTreeSet;

pub(super) const SET: &str = "minecraft:ocean_monuments";
pub(super) const ID: &str = "minecraft:monument";

#[derive(Debug)]
pub(super) struct Monuments<'a> {
    seed: i64,
    biomes: &'a Biomes,
    grid: Grid,
    allowed: BTreeSet<BiomeId>,
    surrounding: BTreeSet<BiomeId>,
}

impl<'a> Monuments<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", SET)?;
        let rule = data.worldgen("structure", ID)?;
        if descriptor["structures"]
            .as_array()
            .is_none_or(|a| a.len() != 1)
            || descriptor["structures"][0]["structure"] != ID
            || descriptor["structures"][0]["weight"] != 1
            || descriptor["placement"]
                .as_object()
                .is_none_or(|a| a.len() != 5)
            || descriptor["placement"]["spread_type"] != "triangular"
            || rule["type"] != "minecraft:ocean_monument"
            || rule.get("terrain_adaptation").is_some()
        {
            return Err(Error::Field("monument"));
        }
        let biomes = terrain.biomes();
        let resolve = |key: &str| -> Result<BTreeSet<BiomeId>, Error> {
            starts::biomes(data, key)?
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biome")))
                .collect()
        };
        Ok(Self {
            seed: terrain.seed(),
            biomes,
            grid: grid(data, SET)?,
            allowed: resolve(rule["biomes"].as_str().ok_or(Error::Field("biomes"))?)?,
            surrounding: resolve("#minecraft:required_ocean_monument_surrounding")?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Building>, Error> {
        if self.grid.candidate(self.seed, chunk)? != chunk {
            return Ok(None);
        }
        let site = Site::new(chunk).ok_or(Error::Chunk(chunk))?;
        let [x, z] = chunk.map(|c| c * 16 + 8);
        let mut biome = self.biomes.noise_cursor();
        if !(-17..=79).any(|q| self.allowed.contains(&biome([x, q * 4, z])))
            || !site.surroundings(|at| self.surrounding.contains(&biome(at)))
        {
            return Ok(None);
        }
        let floor = starts::base_heights(self.seed, self.biomes, [x, z])?.floor;
        if !self
            .allowed
            .contains(&biome([x, floor.div_euclid(4) * 4, z]))
        {
            return Ok(None);
        }
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
        Ok(Some(site.building(&mut random)?))
    }
}
