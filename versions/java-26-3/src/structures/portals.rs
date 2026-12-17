//! Ruined portals use a single Overworld grid with weighted variant retries.

use super::{Error, Terrain, grid};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    placement::Grid,
    portals::{self, Start},
};

#[derive(Debug)]
pub(super) struct Portals<'a> {
    seed: i64,
    grid: Grid,
    layouts: portals::Portals<'a>,
}

impl<'a> Portals<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", portals::SET)?;
        if descriptor["placement"]
            .as_object()
            .is_none_or(|fields| fields.len() != 4)
        {
            return Err(Error::Field("portal placement"));
        }
        let seed = terrain.seed();
        Ok(Self {
            seed,
            grid: grid(data, portals::SET)?,
            layouts: portals::Portals::new(data, terrain.blocks(), seed, terrain.biomes())?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if self.grid.candidate(self.seed, chunk)? != chunk {
            return Ok(None);
        }
        Ok(self.layouts.at_candidate(chunk)?)
    }
}
