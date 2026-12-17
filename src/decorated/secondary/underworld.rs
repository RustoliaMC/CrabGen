//! Nether terrain and decoration in a shared, bounded halo.

use super::{
    BlockRegistry, DataPack, Dimension, Document, Error, Grid, HeightSource, Pos, Provider, Result,
    StateId, record, relevant,
};
use crate::save::entities::{self, Entity};
use crabgen_java_26_4::{
    bastion::{BastionBlocks, Bastions, Resident},
    beardifier::Beardifier,
    fortress::{FortressBlocks, Progress},
    nether,
    nether_features::{DecorationChunk, Features},
    nether_ruins::{self, NetherRuins},
    pieces::Generated,
};
use crabgen_nbt::Compound;
use std::collections::BTreeMap;

pub(super) struct Nether<'a> {
    terrain: &'a nether::Terrain,
    features: Features<'a>,
    starts: Vec<Generated>,
    placement: Option<Placement<'a>>,
    residents: BTreeMap<Pos, Vec<Resident>>,
    progress: Progress,
}

struct Placement<'a> {
    fortress: FortressBlocks,
    bastion: BastionBlocks<'a>,
    ruins: NetherRuins<'a>,
}

impl<'a> Nether<'a> {
    pub(super) fn new(
        data: &DataPack,
        terrain: &'a nether::Terrain,
        structures: bool,
        grid: &Grid,
        difficulty: crabgen_java_26_4::spawn_traits::Difficulty,
    ) -> Result<Self> {
        let mut starts = Vec::new();
        let placement = if structures {
            let bastions = Bastions::new(data, terrain)?;
            let ruins = NetherRuins::new(data, terrain)?;
            for x in grid.first[0] - 8..=grid.last[0] + 8 {
                for z in grid.first[1] - 8..=grid.last[1] + 8 {
                    let owner = [x, z];
                    starts.extend(bastions.complexes().generate(owner)?);
                    starts.extend(bastions.generate(owner)?);
                    starts.extend(ruins.generate(owner)?);
                }
            }
            Some(Placement {
                fortress: FortressBlocks::new(data, terrain.blocks())?,
                bastion: BastionBlocks::new(data, terrain)?.with_difficulty(difficulty),
                ruins,
            })
        } else {
            None
        };
        Ok(Self {
            terrain,
            features: Features::new(data, terrain)?,
            starts,
            placement,
            residents: BTreeMap::new(),
            progress: Progress::default(),
        })
    }
}

impl<'t> Provider for Nether<'t> {
    type Chunk = DecorationChunk;
    type Worker = nether::Worker<'t>;
    type Biome = nether::BiomeId;
    const DIMENSION: Dimension = Dimension::Nether;
    fn registry(&self) -> &BlockRegistry {
        self.terrain.blocks()
    }
    fn worker(&self) -> Self::Worker {
        self.terrain.worker()
    }
    fn prepare(&self, worker: &mut Self::Worker, at: Pos) -> Result<DecorationChunk> {
        let pieces = nether_ruins::influences(at, &self.starts)?;
        let terrain = worker.with_structures(at, &Beardifier::new(pieces, Vec::new()))?;
        Ok(self.features.prepare(terrain)?)
    }
    fn decorate(&mut self, window: [&mut DecorationChunk; 9]) -> Result<usize> {
        let trace = if let Some(place) = &self.placement {
            self.features
                .decorate_center_with::<Error>(window, |world, at, entry, random| {
                    let starts = relevant(&self.starts, at, true);
                    let applied = match entry.id {
                        "minecraft:fortress" => place.fortress.place_linked(
                            world,
                            starts,
                            &mut self.progress,
                            random,
                        )?,
                        "minecraft:bastion_remnant" => {
                            place
                                .bastion
                                .place_linked(world, starts, random, |resident| {
                                    self.residents.entry(at).or_default().push(resident);
                                })?
                        }
                        nether_ruins::PORTAL | nether_ruins::FOSSIL => {
                            place.ruins.place_linked(world, entry.id, starts, random)?
                        }
                        _ => return Ok(None),
                    };
                    Ok(Some(applied))
                })?
        } else {
            self.features.decorate_center(window)?
        };
        Ok(trace.len())
    }
    fn structures(&self, at: Pos, refs: bool) -> Result<Compound> {
        Ok(self
            .progress
            .saved_tag(at, relevant(&self.starts, at, refs))?)
    }
    fn blocks(chunk: &DecorationChunk) -> &[StateId] {
        &chunk.terrain().blocks
    }
    fn biome(&self, id: nether::BiomeId) -> Option<&'static str> {
        self.terrain.biomes().name(id)
    }
    fn noise(worker: &mut Self::Worker, section: [i32; 3]) -> Result<[nether::BiomeId; 64]> {
        Ok(worker.noise_section(section)?)
    }
    fn height(chunk: &DecorationChunk, kind: HeightSource) -> [i64; 37] {
        chunk.map(kind).packed()
    }
    fn fields<'a>(
        &self,
        chunk: &'a DecorationChunk,
    ) -> Result<record::Fields<'a, nether::BiomeId>> {
        let terrain = chunk.terrain();
        let position = terrain.position;
        Ok(record::Fields {
            position,
            blocks: &terrain.blocks,
            biomes: &terrain.biomes,
            structures: self.structures(position, true)?,
            block_ticks: chunk.block_ticks(),
            fluid_ticks: chunk.fluid_ticks(),
            block_entities: chunk.block_entities(),
            marks: chunk.post_processing(),
            maps: chunk.live(),
        })
    }
    fn residents(&self, chunk: &DecorationChunk) -> Result<Option<Document>> {
        let at = chunk.terrain().position;
        let Some(residents) = self.residents.get(&at) else {
            return Ok(None);
        };
        let mut ordinals = BTreeMap::new();
        let mut entries = Vec::with_capacity(residents.len());
        for &resident in residents {
            let count = ordinals.entry((resident.at, resident.id())).or_insert(0u32);
            let uuid = entities::stable_uuid(
                self.terrain.seed(),
                Self::DIMENSION,
                resident.at,
                resident.id(),
                *count,
            );
            *count = count
                .checked_add(1)
                .ok_or(Error::Incomplete("Nether entity count"))?;
            entries.push(Entity::bastion(resident, uuid)?);
        }
        Ok(entities::encode(at, entries)?)
    }
}
