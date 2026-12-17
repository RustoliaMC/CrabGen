//! Validate the active woodland mansion set before attempting the layout.

use super::{Error, Terrain, grid};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    mansions::{self, Start},
    placement::Grid,
};

#[derive(Debug)]
pub(super) struct Mansions<'a> {
    seed: i64,
    grid: Grid,
    layouts: mansions::Mansions<'a>,
}

impl<'a> Mansions<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", mansions::SET)?;
        if descriptor["structures"]
            .as_array()
            .is_none_or(|a| a.len() != 1)
            || descriptor["structures"][0]["structure"] != mansions::ID
            || descriptor["structures"][0]["weight"] != 1
            || descriptor["placement"]["spread_type"] != "triangular"
            || descriptor["placement"]
                .as_object()
                .is_none_or(|a| a.len() != 5)
        {
            return Err(Error::Field("woodland mansion placement"));
        }
        let seed = terrain.seed();
        Ok(Self {
            seed,
            grid: grid(data, mansions::SET)?,
            layouts: mansions::Mansions::new(data, terrain.blocks(), seed, terrain.biomes())?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if self.grid.candidate(self.seed, chunk)? != chunk {
            return Ok(None);
        }
        Ok(self.layouts.at_candidate(chunk)?)
    }
}
