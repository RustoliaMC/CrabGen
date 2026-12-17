//! Generate a bounded Nether or End square after Overworld spawn is known.
//! Terrain and encoding use the same worker pool as the Overworld. Adjacent
//! centers must observe writes made by previous centers.

mod islands;
#[cfg(test)]
mod tests;
mod underworld;

use super::{
    Cancellation, Compute, Dependency, Error, Grid, Phase, Record, Report, check, parallel, record,
};
use crate::{
    ChunkPlan,
    profile::{Dimension, JAVA_26_4, WorldSettings},
    save::{complete, proto},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{decoration::HeightSource, light, pieces::Generated, poi};
use crabgen_nbt::{Compound, Document, Tag};

type Pos = [i32; 2];
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
enum Stage<'a> {
    Full(&'a [light::Section]),
    InitializeLight(&'a [light::Section]),
    Terrain,
}

// Providers collect starts in ascending X, then Z. For a start-only
// dependency the owner group suffices. The reference path still applies
// the full Z and bounding-box checks to all eligible X columns.
fn relevant(starts: &[Generated], [x, z]: Pos, refs: bool) -> &[Generated] {
    let (min, max) = if refs {
        ([x - 8, i32::MIN], [x + 8, i32::MAX])
    } else {
        ([x, z], [x, z])
    };
    let first = starts.partition_point(|s| s.chunk() < min);
    let end = starts.partition_point(|s| s.chunk() <= max);
    &starts[first..end]
}

trait Provider: Sync {
    type Chunk: Send + Sync;
    type Worker;
    type Biome: Ord + Copy;

    const DIMENSION: Dimension;
    fn registry(&self) -> &BlockRegistry;
    fn worker(&self) -> Self::Worker;
    fn prepare(&self, worker: &mut Self::Worker, position: Pos) -> Result<Self::Chunk>;
    fn decorate(&mut self, window: [&mut Self::Chunk; 9]) -> Result<usize>;
    fn structures(&self, at: Pos, refs: bool) -> Result<Compound>;
    fn blocks(chunk: &Self::Chunk) -> &[StateId];
    fn biome(&self, id: Self::Biome) -> Option<&'static str>;
    fn noise(worker: &mut Self::Worker, section: [i32; 3]) -> Result<[Self::Biome; 64]>;
    fn height(chunk: &Self::Chunk, kind: HeightSource) -> [i64; 37];
    fn fields<'a>(&self, chunk: &'a Self::Chunk) -> Result<record::Fields<'a, Self::Biome>>;
    fn residents(&self, chunk: &Self::Chunk) -> Result<Option<Document>>;
}

struct Run<'a, 'w> {
    data: &'a DataPack,
    plan: &'a ChunkPlan,
    pool: &'a mut Compute<'w>,
    stop: &'a Cancellation,
    grid: Grid,
}

pub(crate) fn generate(
    data: &DataPack,
    (settings, difficulty): (WorldSettings, crabgen_java_26_4::spawn_traits::Difficulty),
    dimension: Dimension,
    plan: &ChunkPlan,
    pool: &mut Compute<'_>,
    stop: &Cancellation,
    mut notify: impl FnMut(Phase),
) -> Result<Report> {
    let run = Run {
        data,
        plan,
        pool,
        stop,
        grid: Grid::new(plan)?,
    };
    check(stop)?;
    notify(Phase::Prepare);
    match dimension {
        Dimension::End => {
            let source = crabgen_java_26_4::end::Terrain::new(data, settings.seed)?;
            let provider = islands::Islands::new(data, &source, settings.structures, &run.grid)?;
            run.generate(provider, notify)
        }
        Dimension::Nether => {
            let source = crabgen_java_26_4::nether::Terrain::new(data, settings.seed)?;
            let provider =
                underworld::Nether::new(data, &source, settings.structures, &run.grid, difficulty)?;
            run.generate(provider, notify)
        }
        Dimension::Overworld => Err(Error::Incomplete("Overworld requires spawn selection")),
    }
}

impl Run<'_, '_> {
    fn generate<P: Provider>(
        self,
        mut provider: P,
        mut notify: impl FnMut(Phase),
    ) -> Result<Report> {
        let grid = &self.grid;
        notify(Phase::Terrain);
        let mut chunks = parallel(
            self.pool,
            self.stop,
            grid.positions(),
            grid.width * grid.depth,
            1 << 20,
            |_| provider.worker(),
            |worker, at| provider.prepare(worker, at),
        )?;
        let slots = grid.decorate_windows(&mut chunks, self.stop, &mut notify, |window| {
            provider.decorate(window)
        })?;
        notify(Phase::Lighting);
        check(self.stop)?;
        let context = Encoding {
            lights: light::Rules::load(self.data, provider.registry())?,
            points: poi::Rules::load(self.data, provider.registry())?,
            provider: &provider,
            grid,
        };
        let positions = self
            .plan
            .regions()
            .flat_map(|mask| mask.chunks())
            .map(|c| [c.x, c.z]);
        let count = usize::try_from(self.plan.chunk_count()).map_err(|_| Error::Bounds)?;
        let records = parallel(
            self.pool,
            self.stop,
            positions,
            count,
            8 << 20,
            |_| (provider.worker(), context.lights.worker()),
            |(worker, lights), at| context.illuminated(worker, lights, &chunks, at),
        )?;
        notify(Phase::Neighbors);
        let support = parallel(
            self.pool,
            self.stop,
            grid.support().iter().copied(),
            grid.support().len(),
            8 << 20,
            |_| (provider.worker(), None),
            |(worker, lights), (position, stage)| {
                context.support(worker, lights, &chunks, position, stage)
            },
        )?;
        Ok(Report {
            records,
            support,
            slots,
            prepared: chunks.len(),
            missing: std::collections::BTreeSet::new(),
        })
    }
}

struct Encoding<'a, P: Provider> {
    lights: light::Rules,
    points: poi::Rules,
    grid: &'a Grid,
    provider: &'a P,
}

impl<P: Provider> Encoding<'_, P> {
    fn illuminated(
        &self,
        worker: &mut P::Worker,
        lights: &mut light::Worker<'_>,
        chunks: &[P::Chunk],
        at: Pos,
    ) -> Result<Record> {
        let window = self.grid.neighbors(chunks, at)?;
        let states = window.map(P::blocks);
        let roles = self.grid.light_window(at);
        let layers = match P::DIMENSION {
            Dimension::End => lights.end_at(states, roles)?,
            Dimension::Nether => lights.nether_at(states, roles)?,
            Dimension::Overworld => return Err(Error::Incomplete("wrong light height")),
        };
        let stage = if roles[4] == light::Status::Full {
            Stage::Full(&layers)
        } else {
            Stage::InitializeLight(&layers)
        };
        self.encode(worker, window[4], stage)
    }

    fn support<'a>(
        &'a self,
        worker: &mut P::Worker,
        lights: &mut Option<light::Worker<'a>>,
        chunks: &[P::Chunk],
        at @ [x, z]: Pos,
        stage: Dependency,
    ) -> Result<Record> {
        let dim = P::DIMENSION;
        let doc = match stage {
            Dependency::StructureStarts => {
                proto::structure_starts(dim, at, self.provider.structures(at, false)?)?
            }
            Dependency::NoiseBiomes => {
                let noise = JAVA_26_4
                    .sections(dim)
                    .map(|y| P::noise(worker, [x, i32::from(y), z]))
                    .collect::<Result<Vec<_>>>()?;
                proto::noise_biomes(dim, at, self.provider.structures(at, true)?, &noise, |id| {
                    self.provider.biome(id)
                })?
            }
            Dependency::InitializeLight => {
                let lights = lights.get_or_insert_with(|| self.lights.worker());
                return self.illuminated(worker, lights, chunks, at);
            }
            Dependency::Terrain => {
                return self.encode(worker, self.grid.chunk(chunks, at)?, Stage::Terrain);
            }
        };
        record::early(at, &doc)
    }

    fn encode(&self, worker: &mut P::Worker, chunk: &P::Chunk, stage: Stage<'_>) -> Result<Record> {
        let fields = self.provider.fields(chunk)?;
        let position @ [x, z] = fields.position;
        let points = self
            .points
            .record_256(position, fields.blocks)?
            .as_ref()
            .map(record::bytes)
            .transpose()?;
        let mut doc = record::fields(
            P::DIMENSION,
            self.provider.registry(),
            |id| self.provider.biome(id),
            fields,
        )?;
        let entities = self.provider.residents(chunk)?;
        let residents = entities
            .as_ref()
            .and_then(|doc| doc.root.get("Entities"))
            .and_then(Tag::as_list)
            .map_or(0, <[_]>::len);
        let entities = if let Stage::Full(light) = stage {
            complete::finish(P::DIMENSION, &mut doc, light)?;
            entities.as_ref().map(record::bytes).transpose()?
        } else {
            let noise = if matches!(stage, Stage::Terrain) {
                Some(|y: i8| {
                    let quarts = P::noise(worker, [x, i32::from(y), z])?;
                    Ok(proto::noise_palette(y, &quarts, &mut |id| {
                        self.provider.biome(id)
                    })?)
                })
            } else {
                None
            };
            record::partial(&mut doc, entities, |kind| P::height(chunk, kind), noise)?;
            if let Stage::InitializeLight(light) = stage {
                complete::attach_light(P::DIMENSION, &mut doc.root, light)?;
            }
            None
        };
        Ok(Record {
            position,
            terrain: record::bytes(&doc)?,
            points,
            entities,
            carts: 0,
            guardians: 0,
            creatures: 0,
            residents,
        })
    }
}
