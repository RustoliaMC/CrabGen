//! End islands, features and initial structure and spike entities.

use super::{
    BlockRegistry, DataPack, Dimension, Document, Error, HeightSource, Pos, Provider, Result,
    StateId, record,
};
use crate::save::entities::{self, Entity};
use crabgen_java_26_4::{
    end,
    end_city::Cities,
    end_features::{DecorationChunk, Entity as Spawn, Features},
    pieces,
};
use std::collections::BTreeMap;

pub(super) struct Islands<'a> {
    terrain: &'a end::Terrain,
    features: Features<'a>,
    cities: Option<Cities>,
}

impl<'a> Islands<'a> {
    pub(super) fn new(
        data: &DataPack,
        terrain: &'a end::Terrain,
        structures: bool,
    ) -> Result<Self> {
        Ok(Self {
            terrain,
            features: Features::new(data, terrain, structures)?,
            cities: structures.then(|| Cities::new(data, terrain)).transpose()?,
        })
    }
}

impl<'t> Provider for Islands<'t> {
    type Chunk = DecorationChunk;
    type Biome = end::BiomeId;
    type Worker = end::Worker<'t>;
    const DIMENSION: Dimension = Dimension::End;

    fn registry(&self) -> &BlockRegistry {
        self.terrain.blocks()
    }
    fn worker(&self) -> Self::Worker {
        self.terrain.worker()
    }
    fn prepare(&self, worker: &mut Self::Worker, at: Pos) -> Result<DecorationChunk> {
        Ok(self.features.prepare(worker.generate_terrain(at)?)?)
    }
    fn row(&mut self, strip: &mut [DecorationChunk]) -> Result<usize> {
        Ok(self
            .features
            .decorate_row(strip)?
            .iter()
            .map(Vec::len)
            .sum())
    }
    fn blocks(chunk: &DecorationChunk) -> &[StateId] {
        &chunk.terrain().blocks
    }
    fn biome(&self, id: end::BiomeId) -> Option<&'static str> {
        self.terrain.biomes().name(id)
    }
    fn noise(worker: &mut Self::Worker, section: [i32; 3]) -> Result<[end::BiomeId; 64]> {
        Ok(worker.noise_section(section)?)
    }
    fn height(chunk: &DecorationChunk, kind: HeightSource) -> [i64; 37] {
        chunk.map(kind).packed()
    }
    fn fields<'a>(
        &self,
        worker: &mut Self::Worker,
        chunk: &'a DecorationChunk,
    ) -> Result<record::Fields<'a, end::BiomeId>> {
        let terrain = chunk.terrain();
        let position = terrain.position;
        let structures = if chunk.structures().is_empty() {
            // Outer terrain-only neighbors have no decoration slot yet.
            let nearby = if let Some(cities) = &self.cities {
                cities.nearby(worker, position)?
            } else {
                Vec::new()
            };
            pieces::structures(position, &nearby)?
        } else {
            chunk.structures().clone()
        };
        Ok(record::Fields {
            position,
            blocks: &terrain.blocks,
            biomes: &terrain.biomes,
            structures,
            block_ticks: &[],
            fluid_ticks: &[],
            block_entities: chunk.block_entities(),
            marks: chunk.postprocessing(),
            maps: chunk.live(),
        })
    }
    fn residents(&self, chunk: &DecorationChunk) -> Result<Option<Document>> {
        let mut ordinals = BTreeMap::new();
        let mut entries = Vec::new();
        for &spawn in chunk.entities() {
            let count = ordinals.entry((spawn.at(), spawn.id())).or_insert(0u32);
            let uuid = entities::stable_uuid(
                self.terrain.seed(),
                Self::DIMENSION,
                spawn.at(),
                spawn.id(),
                *count,
            );
            *count = count
                .checked_add(1)
                .ok_or(Error::Incomplete("End entity count"))?;
            entries.push(match spawn {
                Spawn::Crystal { at, yaw } => Entity::end_crystal(at, yaw, uuid),
                Spawn::Elytra { at, facing } => Entity::elytra(at, facing, uuid),
                Spawn::Shulker(at) => Entity::shulker(at, uuid),
            });
        }
        Ok(entities::encode(chunk.terrain().position, entries)?)
    }
}
