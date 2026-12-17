//! Generate a bounded Nether or End square after Overworld spawn is known.
//! Terrain and encoding use the same worker pool as the Overworld. Adjacent
//! centers must observe writes made in previous rows.

mod islands;
mod underworld;

use super::{Cancellation, Compute, Error, Grid, Phase, Record, Report, check, parallel, record};
use crate::{
    ChunkPlan,
    profile::{Dimension, WorldSettings},
    save::{complete, proto},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{decoration::HeightSource, light, poi};
use crabgen_nbt::{Document, Tag};

type Pos = [i32; 2];
type Result<T> = std::result::Result<T, Error>;

trait Provider: Sync {
    type Chunk: Send + Sync;
    type Worker;
    type Biome: Ord + Copy;

    const DIMENSION: Dimension;
    fn registry(&self) -> &BlockRegistry;
    fn worker(&self) -> Self::Worker;
    fn prepare(&self, worker: &mut Self::Worker, position: Pos) -> Result<Self::Chunk>;
    fn row(&mut self, strip: &mut [Self::Chunk]) -> Result<usize>;
    fn blocks(chunk: &Self::Chunk) -> &[StateId];
    fn biome(&self, id: Self::Biome) -> Option<&'static str>;
    fn noise(worker: &mut Self::Worker, section: [i32; 3]) -> Result<[Self::Biome; 64]>;
    fn height(chunk: &Self::Chunk, kind: HeightSource) -> [i64; 37];
    fn fields<'a>(
        &self,
        worker: &mut Self::Worker,
        chunk: &'a Self::Chunk,
    ) -> Result<record::Fields<'a, Self::Biome>>;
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
    (settings, difficulty): (WorldSettings, super::fresh::Difficulty),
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
            let provider = islands::Islands::new(data, &source, settings.structures)?;
            run.generate(provider, notify)
        }
        Dimension::Nether => {
            let source = crabgen_java_26_4::nether::Terrain::new(data, settings.seed)?;
            let provider = underworld::Nether::new(
                data,
                &source,
                settings.structures,
                &run.grid,
                super::resident_difficulty(difficulty),
            )?;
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
        let total = grid.depth - 2;
        let mut slots = 0;
        for done in 0..total {
            notify(Phase::Decoration { done, total });
            check(self.stop)?;
            slots += provider.row(&mut chunks[done * grid.width..(done + 3) * grid.width])?;
        }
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
            |(worker, lights), at| {
                let window = grid.neighbors(&chunks, at)?;
                let states = window.map(P::blocks);
                let light = match P::DIMENSION {
                    Dimension::End => lights.end(states)?,
                    Dimension::Nether => lights.nether(states)?,
                    Dimension::Overworld => return Err(Error::Incomplete("wrong light height")),
                };
                context.encode(worker, window[4], Some(&light))
            },
        )?;
        notify(Phase::Neighbors);
        let border = grid
            .positions()
            .zip(&chunks)
            .filter(|(p, _)| !grid.is_target(*p))
            .map(|(_, c)| c);
        let support = parallel(
            self.pool,
            self.stop,
            border,
            chunks.len() - count,
            8 << 20,
            |_| provider.worker(),
            |worker, chunk| context.encode(worker, chunk, None),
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
    fn encode(
        &self,
        worker: &mut P::Worker,
        chunk: &P::Chunk,
        light: Option<&[light::Section]>,
    ) -> Result<Record> {
        let fields = self.provider.fields(worker, chunk)?;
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
        let entities = if let Some(light) = light {
            complete::finish(P::DIMENSION, &mut doc, light)?;
            entities.as_ref().map(record::bytes).transpose()?
        } else {
            let noise = match self.grid.stage(position, None) {
                Some(record::Stage::Terrain(_)) => Some(|y: i8| {
                    let quarts = P::noise(worker, [x, i32::from(y), z])?;
                    Ok(proto::noise_palette(y, &quarts, &mut |id| {
                        self.provider.biome(id)
                    })?)
                }),
                Some(record::Stage::InitializeLight) => None,
                _ => return Err(Error::Incomplete("neighbor status")),
            };
            record::partial(&mut doc, entities, |kind| P::height(chunk, kind), noise)?;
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
