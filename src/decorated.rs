//! Bounded seed-to-record trials for the normal Java 26.4 Overworld.
//!
//! A single worker budget covers terrain, lighting and encoding. The mutable
//! placement sweep runs in a fixed order between those parallel phases.
//! Records use the full chunk wire format to probe stock loading. Missing
//! structure families and creature population preclude production saves.

mod record;
pub use record::Record;

use crate::{ChunkPlan, save::complete};
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    light,
    neighborhood::{self, DecorationChunk, Features, Pass, StructurePass},
    pieces, placement, poi,
    structures::{self, Tile},
    terrain::{self, Terrain},
};
use crabgen_scheduler::{Cancellation, Job, Outcome, Pool};
use std::collections::BTreeSet;

/// One layer for lighting, one for cross-chunk writes and one for reads.
const HALO: i32 = 3;
const LIMIT: i32 = 32;

/// A bounded, non-publishing generation experiment.
#[derive(Debug)]
pub struct Trial {
    /// Effective signed seed.
    pub seed: i64,
    /// At most 32 target chunks per axis.
    pub plan: ChunkPlan,
    /// Compute initial geometry, terrain adjustments and available structure placements.
    pub structures: bool,
}

/// Records for the selected area only, before stock startup.
#[derive(Debug)]
pub struct Report {
    /// Number of terrain chunks, including dependency layers.
    pub prepared: usize,
    /// Number of structure and feature slots processed across all centers.
    pub slots: usize,
    /// Linked structures still lacking placement at a decoration center.
    pub missing: BTreeSet<String>,
    /// Ordered by the plan's region traversal, independent of CPU scheduling.
    pub records: Vec<Record>,
    /// Neighboring progress needed to avoid repeating completed decoration.
    /// These records are partial and never count towards target coverage.
    pub support: Vec<Record>,
}

/// Failure aborting a trial before any records can be published.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Input too large or too close to the edge for all dependencies.
    #[error("trial needs at most 32 chunks per axis and room for all dependencies")]
    Bounds,
    /// A required input or output was absent.
    #[error("incomplete decorated area: {0}")]
    Incomplete(&'static str),
    /// The caller requested cancellation.
    #[error("decorated trial cancelled")]
    Cancelled,
    /// Could not run a bounded parallel phase.
    #[error(transparent)]
    Pool(#[from] crabgen_scheduler::Error),
    /// Invalid terrain data or terrain generation failure.
    #[error(transparent)]
    Terrain(#[from] terrain::Error),
    /// Structure placement table unavailable.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Invalid geometry or reference list.
    #[error(transparent)]
    Structures(#[from] structures::Error),
    /// Could not encode local starts.
    #[error(transparent)]
    Pieces(#[from] pieces::Error),
    /// Feature selection or placement failed.
    #[error(transparent)]
    Feature(#[from] neighborhood::Error),
    /// Failed to compute initial lighting.
    #[error(transparent)]
    Light(#[from] light::Error),
    /// Invalid point of interest.
    #[error(transparent)]
    Poi(#[from] poi::Error),
    /// Malformed terrain record.
    #[error(transparent)]
    Complete(#[from] complete::Error),
    /// Could not recover noise biome labels for an outer terrain record.
    #[error(transparent)]
    Biomes(#[from] crabgen_java_26_4::biomes::Error),
    /// Malformed pre-zoom biome field.
    #[error(transparent)]
    Proto(#[from] crate::save::proto::Error),
    /// Invalid mob or cart entity record.
    #[error(transparent)]
    Entity(#[from] crate::save::entities::Error),
    /// NBT encoding failed.
    #[error(transparent)]
    Nbt(#[from] crabgen_nbt::Error),
}

struct Grid {
    first: [i32; 2],
    last: [i32; 2],
    width: usize,
    depth: usize,
}

impl Grid {
    fn new(plan: &ChunkPlan) -> Result<Self, Error> {
        let first = [*plan.x().start() - HALO, *plan.z().start() - HALO];
        let last = [*plan.x().end() + HALO, *plan.z().end() + HALO];
        let side = |a: i32, b: i32| {
            if a < -1_875_000 + 8 || b >= 1_875_000 - 8 || b - a >= LIMIT + 2 * HALO {
                return Err(Error::Bounds);
            }
            usize::try_from(b - a + 1).map_err(|_| Error::Bounds)
        };
        Ok(Self {
            first,
            last,
            width: side(first[0], last[0])?,
            depth: side(first[1], last[1])?,
        })
    }

    fn stage(&self, at: [i32; 2]) -> Option<record::Stage<'static>> {
        let [x, z] = [0, 1].map(|k| (at[k] - self.first[k]).min(self.last[k] - at[k]));
        match x.min(z) {
            0 => Some(record::Stage::Terrain),
            1 | 2 => Some(record::Stage::InitializeLight),
            _ => None,
        }
    }

    fn positions(&self) -> impl Iterator<Item = [i32; 2]> {
        (self.first[1]..=self.last[1])
            .flat_map(|z| (self.first[0]..=self.last[0]).map(move |x| [x, z]))
    }

    fn neighbors<'a>(
        &self,
        chunks: &'a [DecorationChunk],
        at: [i32; 2],
    ) -> Result<[&'a DecorationChunk; 9], Error> {
        let [x, z] = [0, 1].map(|k| at[k] - self.first[k]);
        if !(1..self.last[0] - self.first[0]).contains(&x)
            || !(1..self.last[1] - self.first[1]).contains(&z)
            || chunks.len() != self.width * self.depth
        {
            return Err(Error::Bounds);
        }
        let x = usize::try_from(x).map_err(|_| Error::Bounds)?;
        let z = usize::try_from(z).map_err(|_| Error::Bounds)?;
        let offset = x - 1 + (z - 1) * self.width;
        Ok(std::array::from_fn(|i| {
            &chunks[offset + i % 3 + i / 3 * self.width]
        }))
    }
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

// Workers finish out of order. Reassemble each phase by the scheduler's
// sequence number before handing it to the next phase.
fn parallel<I, W, T>(
    pool: &mut Pool,
    stop: &Cancellation,
    items: I,
    count: usize,
    bytes: u64,
    init: impl Fn(usize) -> W + Sync,
    execute: impl Fn(&mut W, I::Item) -> Result<T, Error> + Sync,
) -> Result<Vec<T>, Error>
where
    I: Iterator,
    I::Item: Send,
    T: Send,
{
    let mut out: Vec<_> = (0..count).map(|_| None).collect();
    let report = pool.run(
        vec![Job::new(items, bytes)?],
        init,
        |worker, task| {
            check(stop)?;
            execute(worker, task.item)
        },
        |id, item| {
            let index = usize::try_from(id.sequence).map_err(|_| Error::Bounds)?;
            let slot = out
                .get_mut(index)
                .ok_or(Error::Incomplete("output index"))?;
            if slot.replace(item).is_some() {
                return Err(Error::Incomplete("duplicate result"));
            }
            Ok(())
        },
    )?;
    for job in report.jobs {
        match job.outcome {
            Outcome::Completed => (),
            Outcome::Cancelled => return Err(Error::Cancelled),
            Outcome::Failed(_, e) => return Err(e),
        }
    }
    check(stop)?;
    out.into_iter()
        .map(|item| item.ok_or(Error::Incomplete("missing result")))
        .collect()
}

impl Trial {
    /// Generate the trial in memory without reading or writing a save.
    /// Budget the resident area separately from transient pool reservations.
    /// Each worker requires up to 8 MiB in per-task reservations in addition
    /// to its reusable scratch. Cancel at chunk or placement-row boundaries.
    ///
    /// # Errors
    ///
    /// Rejects invalid bounds, missing version data, unsupported features,
    /// invalid placement or lighting inputs and failed worker phases.
    pub fn run(
        &self,
        data: &DataPack,
        pool: &mut Pool,
        stop: &Cancellation,
    ) -> Result<Report, Error> {
        let grid = Grid::new(&self.plan)?;
        check(stop)?;
        let source = Terrain::overworld(data, self.seed)?;
        let features = Features::new(data, &source)?;
        let tile = if self.structures {
            let placements = placement::Placements::overworld(data)?;
            let geometry = structures::Structures::overworld(data, &source, &placements)?;
            Some(geometry.tile(grid.first, grid.last)?)
        } else {
            None
        };
        let mut chunks = parallel(
            pool,
            stop,
            grid.positions(),
            grid.width * grid.depth,
            1 << 20,
            |_| source.worker(),
            |worker, at| {
                let chunk = if let Some(tile) = &tile {
                    worker.with_structures(at, &tile.density(at)?)?
                } else {
                    worker.generate_terrain(at)?
                };
                Ok(features.prepare(chunk)?)
            },
        )?;
        let mut pass = tile
            .as_ref()
            .map(|tile| StructurePass::new(data, &source, tile)?.with_monuments(data, &source))
            .transpose()?;
        let mut slots = 0;
        for row in 0..grid.depth - 2 {
            check(stop)?;
            let strip = &mut chunks[row * grid.width..(row + 3) * grid.width];
            let events = features.row_with_structures(strip, Pass::AllFeatures, pass.as_mut())?;
            slots += events.iter().map(Vec::len).sum::<usize>();
        }
        let missing = missing(&grid, tile.as_ref())?;
        let context = Encoding {
            source: &source,
            grid: &grid,
            chunks: &chunks,
            tile: tile.as_ref(),
            pass: pass.as_ref(),
            lights: light::Rules::load(data, source.blocks())?,
            points: poi::Rules::load(data, source.blocks())?,
        };
        let records = context.selected(&self.plan, pool, stop)?;
        let support = context.neighbors(pool, stop)?;
        Ok(Report {
            prepared: chunks.len(),
            slots,
            missing,
            records,
            support,
        })
    }
}

struct Encoding<'a> {
    source: &'a Terrain,
    grid: &'a Grid,
    chunks: &'a [DecorationChunk],
    tile: Option<&'a Tile>,
    pass: Option<&'a StructurePass<'a>>,
    lights: light::Rules,
    points: poi::Rules,
}

impl Encoding<'_> {
    fn tag(&self, at: [i32; 2]) -> Result<crabgen_nbt::Compound, Error> {
        if let (Some(tile), Some(pass)) = (self.tile, self.pass) {
            record::placed_tag(tile, pass, at)
        } else {
            Ok(pieces::structures(at, &[])?)
        }
    }

    fn selected(
        &self,
        plan: &ChunkPlan,
        pool: &mut Pool,
        stop: &Cancellation,
    ) -> Result<Vec<Record>, Error> {
        let lights = &self.lights;
        let positions = plan.regions().flat_map(|mask| mask.chunks());
        let count = usize::try_from(plan.chunk_count()).map_err(|_| Error::Bounds)?;
        parallel(
            pool,
            stop,
            positions,
            count,
            8 << 20,
            |_| lights.worker(),
            |worker, pos| {
                let at = [pos.x, pos.z];
                let window = self.grid.neighbors(self.chunks, at)?;
                let lit = worker.compute(window.map(|chunk| chunk.terrain().blocks.as_slice()))?;
                record::encode(
                    self.source,
                    window[4],
                    record::Stage::Full(&lit),
                    &self.points,
                    self.tag(at)?,
                )
            },
        )
    }

    fn neighbors(&self, pool: &mut Pool, stop: &Cancellation) -> Result<Vec<Record>, Error> {
        let border = self
            .chunks
            .iter()
            .filter_map(|chunk| {
                let at = chunk.terrain().position;
                let stage = self.grid.stage(at)?;
                Some((chunk, at, stage))
            })
            .collect::<Vec<_>>();
        let count = border.len();
        parallel(
            pool,
            stop,
            border.into_iter(),
            count,
            8 << 20,
            |_| (),
            |(), (chunk, at, stage)| {
                record::encode(self.source, chunk, stage, &self.points, self.tag(at)?)
            },
        )
    }
}

fn missing(grid: &Grid, tile: Option<&Tile>) -> Result<BTreeSet<String>, Error> {
    let mut missing = BTreeSet::new();
    if let Some(tile) = tile {
        for [x, z] in grid
            .positions()
            .filter(|p| (0..2).all(|i| p[i] > grid.first[i] && p[i] < grid.last[i]))
        {
            for start in tile.starts() {
                let id = start.structure();
                if !matches!(
                    id,
                    "minecraft:mineshaft" | "minecraft:mineshaft_mesa" | "minecraft:monument"
                ) && !missing.contains(id)
                    && !tile.linked([x, z], id)?.is_empty()
                {
                    missing.insert(id.to_owned());
                }
            }
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests;
