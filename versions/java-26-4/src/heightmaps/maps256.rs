//! Snapshot world-generation heights before either dimension starts decorating.
//! The Nether and End share a bottom of zero and a build height of 256.

use super::{Error, Heightmap, Heightmaps, Kind, Rules, StateId};
use crate::decoration::HeightSource;

#[derive(Debug)]
pub(crate) struct Maps256 {
    surface: Box<Heightmap>,
    floor: Box<Heightmap>,
    live: Box<Heightmaps>,
}

impl Maps256 {
    pub(crate) fn new(rules: &Rules, states: &[StateId]) -> Result<Self, Error> {
        let live = Box::new(rules.compute_256(states)?);
        Ok(Self {
            surface: Box::new(live.get(Kind::WorldSurface).clone()),
            floor: Box::new(live.get(Kind::OceanFloor).clone()),
            live,
        })
    }

    pub(crate) fn live(&self) -> &Heightmaps {
        &self.live
    }

    pub(crate) fn map(&self, source: HeightSource) -> &Heightmap {
        match source {
            HeightSource::WorldSurfaceWg => &self.surface,
            HeightSource::OceanFloorWg => &self.floor,
            HeightSource::Live(kind) => self.live.get(kind),
        }
    }

    pub(crate) fn get(&self, source: HeightSource) -> &[u16; 256] {
        self.map(source).relative()
    }

    pub(crate) fn replace(
        &mut self,
        rules: &Rules,
        states: &mut [StateId],
        slot: usize,
        state: StateId,
    ) -> Option<StateId> {
        rules.replace(&mut self.live, states, slot, state)
    }
}
