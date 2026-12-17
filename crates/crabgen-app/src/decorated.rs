//! Bounded seed-to-record trials for all three Java 26.4 dimensions.
//!
//! A single worker budget covers terrain, lighting and encoding. The mutable
//! placement sweep runs in a fixed order between those parallel phases.
//! Records use the full chunk wire format to probe stock loading. Order-sensitive
//! decoration and incomplete population parity still require comparison.

mod footprint;
pub mod stream;
use footprint::{Dependency, Footprint};
mod record;
mod secondary;
pub use record::Record;
pub(crate) use secondary::generate as generate_dimension;

use crate::{
    ChunkPlan,
    profile::Preset,
    save::{complete, fresh},
};
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    bonus, flat, light,
    neighborhood::{self, DecorationChunk, Features, StructurePass},
    pieces, placement, poi, population_rules, spawn, spawn_traits, structures,
    terrain::{self, Terrain},
};
use crabgen_scheduler::{Cancellation, Job, Outcome, Pool};
use std::{collections::BTreeSet, sync::Arc};

/// Prepare the three inner rings through unzoomed biomes. Structure planning
/// extends eight chunks beyond this working grid.
const HALO: i32 = 3;
const LIMIT: i32 = 32;

/// First candidate for the global spawn search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpawnSearch {
    /// Derive the default location from the generator's climate.
    #[default]
    Climate,
    /// Begin in the chunk containing this block X and Z.
    Near([i32; 2]),
    /// Use a block in the selected area without searching for a surface.
    Exact([i32; 3]),
}

/// Active computation phase. No output is durable at this point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Prepare registry, placement and start geometry.
    Prepare,
    /// Compute carved blocks and prime heightmaps in parallel.
    Terrain,
    /// Apply feature and structure slots in deterministic order.
    Decoration {
        /// Finished center columns.
        done: usize,
        /// Total number of center columns.
        total: usize,
    },
    /// Resolve spawn, light, populate and encode the target chunks.
    Lighting,
    /// Encode adjacent partial chunks.
    Neighbors,
}

/// A bounded, non-publishing generation experiment.
#[derive(Debug)]
pub struct Trial {
    /// Effective signed seed.
    pub seed: i64,
    /// Stock generator for the Overworld.
    pub preset: Preset,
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
    /// Failed to resolve spawn from the live terrain.
    #[error(transparent)]
    Spawn(#[from] spawn::Error),
    /// Bonus chest placement failed.
    #[error(transparent)]
    Bonus(#[from] bonus::Error),
    /// Missing candidate in a bounded spawn search.
    #[error(
        "spawn search needs chunk {0:?} outside the selection. Recenter the area or use --spawn-at-center"
    )]
    SpawnOutside([i32; 2]),
    /// A linked structure would be missing from the save.
    #[error("missing structure placement for {0}")]
    Unplaced(String),
    /// Input too large or too close to the edge for all dependencies.
    #[error("trial needs at most 32 chunks per axis and room for all dependencies")]
    Bounds,
    /// A streamed dimension needs space for its full support area.
    #[error(
        "streaming needs at most 128 chunks per axis and room for eleven support chunks per edge"
    )]
    StreamBounds,
    /// End generation failed.
    #[error(transparent)]
    End(#[from] crabgen_java_26_4::end::Error),
    /// End features generation failed.
    #[error(transparent)]
    EndFeatures(#[from] crabgen_java_26_4::end_features::Error),
    /// End city generation failed.
    #[error(transparent)]
    EndCity(#[from] crabgen_java_26_4::end_city::Error),
    /// Nether generation failed.
    #[error(transparent)]
    Nether(#[from] crabgen_java_26_4::nether::Error),
    /// Nether features generation failed.
    #[error(transparent)]
    NetherFeatures(#[from] crabgen_java_26_4::nether_features::Error),
    /// Bastion generation failed.
    #[error(transparent)]
    Bastion(#[from] crabgen_java_26_4::bastion::Error),
    /// Nether fossil or ruined portal generation failed.
    #[error(transparent)]
    NetherRuins(#[from] crabgen_java_26_4::nether_ruins::Error),
    /// Fortress generation failed.
    #[error(transparent)]
    Fortress(#[from] crabgen_java_26_4::fortress::Error),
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
    /// Invalid default Superflat profile or coordinates.
    #[error(transparent)]
    Flat(#[from] flat::Error),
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
    /// Initial population decisions could not be made on this terrain.
    #[error(transparent)]
    Population(#[from] crabgen_java_26_4::population_rules::Error),
    /// Invalid mob or cart entity record.
    #[error(transparent)]
    Entity(#[from] crate::save::entities::Error),
    /// NBT encoding failed.
    #[error(transparent)]
    Nbt(#[from] crabgen_nbt::Error),
}

/// Single-world callers keep their existing transient limits. Batches
/// reserve each working set before admission to one shared team.
pub(crate) enum Compute<'a> {
    Dedicated(&'a mut Pool),
    Shared(&'a crabgen_scheduler::team::Lane<'a>),
}

#[derive(Clone)]
struct Grid {
    footprint: Arc<Footprint>,
    columns: bool,
    targets: ChunkPlan,
    first: [i32; 2],
    last: [i32; 2],
    width: usize,
    depth: usize,
}

impl Grid {
    fn new(plan: &ChunkPlan) -> Result<Self, Error> {
        Self::bounded(plan, LIMIT)
    }

    fn bounded(plan: &ChunkPlan, limit: i32) -> Result<Self, Error> {
        let first = [*plan.x().start() - HALO, *plan.z().start() - HALO];
        let last = [*plan.x().end() + HALO, *plan.z().end() + HALO];
        let side = |a: i32, b: i32| {
            if a < -1_875_000 + 8 || b >= 1_875_000 - 8 || b - a >= limit + 2 * HALO {
                return Err(Error::Bounds);
            }
            usize::try_from(b - a + 1).map_err(|_| Error::Bounds)
        };
        let width = side(first[0], last[0])?;
        let depth = side(first[1], last[1])?;
        Ok(Self {
            first,
            last,
            width,
            depth,
            targets: plan.clone(),
            footprint: Arc::new(Footprint::new(plan)?),
            columns: false,
        })
    }

    fn is_target(&self, at: [i32; 2]) -> bool {
        self.targets
            .contains(crabgen_anvil::ChunkPos::new(at[0], at[1]))
    }

    fn origin(
        &self,
        data: &DataPack,
        source: &Terrain,
        search: Option<SpawnSearch>,
    ) -> Result<Option<spawn::Origin>, Error> {
        let origin = match search {
            Some(SpawnSearch::Climate) => {
                Some(spawn::Origin::find(data, source.biomes().router())?)
            }
            Some(SpawnSearch::Near(block)) => Some(spawn::Origin::near(block)?),
            Some(SpawnSearch::Exact([x, y, z])) => {
                if !(-64..320).contains(&y) || !self.is_target([x >> 4, z >> 4]) {
                    return Err(Error::SpawnOutside([x >> 4, z >> 4]));
                }
                None
            }
            None => None,
        };
        if let Some(origin) = origin
            && !self.is_target(origin.chunk())
        {
            return Err(Error::SpawnOutside(origin.chunk()));
        }

        Ok(origin)
    }

    fn terrain(
        &self,
        source: &Terrain,
        features: &Features<'_>,
        tile: Option<&structures::Tile>,
        flat: Option<flat::Flat>,
        pool: &mut Compute<'_>,
        stop: &Cancellation,
    ) -> Result<Vec<DecorationChunk>, Error> {
        parallel(
            pool,
            stop,
            self.positions(),
            self.width * self.depth,
            1 << 20,
            |_| source.worker(),
            |worker, at| {
                let chunk = if let Some(flat) = flat {
                    flat.generate_terrain(at)?
                } else if let Some(tile) = tile {
                    worker.with_structures(at, &tile.density(at)?)?
                } else {
                    worker.generate_terrain(at)?
                };
                Ok(features.prepare(chunk)?)
            },
        )
    }

    fn decorate(
        &self,
        chunks: &mut [DecorationChunk],
        features: &Features<'_>,
        mut pass: Option<&mut StructurePass<'_>>,
        stop: &Cancellation,
        notify: &mut impl FnMut(Phase),
    ) -> Result<usize, Error> {
        self.decorate_windows(chunks, stop, notify, |window| {
            Ok(features.decorate_center(window, pass.as_deref_mut())?.len())
        })
    }

    fn spawn(
        &self,
        origin: spawn::Origin,
        rules: &spawn::Rules,
        chunks: &[DecorationChunk],
    ) -> Result<spawn::Spawn, Error> {
        rules.search(origin, |at| {
            // A partial neighbor lacks completed cross-boundary writes.
            if !self.is_target(at) {
                return Err(Error::SpawnOutside(at));
            }
            Ok(self.neighbors(chunks, at)?[4].terrain().blocks.as_slice())
        })
    }

    fn bonus(
        &self,
        data: &DataPack,
        source: &Terrain,
        features: &Features<'_>,
        chunks: &mut [DecorationChunk],
        spawn: [i32; 3],
    ) -> Result<(), Error> {
        let [x, _, z] = spawn;
        let chest = bonus::BonusChest::new(data, source.blocks())?;
        let indices = self.indices(chunks.len(), [x >> 4, z >> 4])?;
        let window = chunks
            .get_disjoint_mut(indices)
            .map_err(|_| Error::Bounds)?;
        let mut random = bonus::random(source.seed(), spawn);
        features
            .place_bonus(&chest, window, spawn, &mut random)?
            .ok_or(Error::Incomplete("no bonus chest site in spawn chunk"))?;
        Ok(())
    }

    fn positions(&self) -> impl Iterator<Item = [i32; 2]> {
        (self.first[1]..=self.last[1])
            .flat_map(|z| (self.first[0]..=self.last[0]).map(move |x| [x, z]))
    }

    fn neighbors<'a, T>(&self, chunks: &'a [T], at: [i32; 2]) -> Result<[&'a T; 9], Error> {
        Ok(self.indices(chunks.len(), at)?.map(|i| &chunks[i]))
    }

    fn indices(&self, count: usize, at: [i32; 2]) -> Result<[usize; 9], Error> {
        let [x, z] = [0, 1].map(|k| at[k] - self.first[k]);
        if !(1..self.last[0] - self.first[0]).contains(&x)
            || !(1..self.last[1] - self.first[1]).contains(&z)
            || count != self.width * self.depth
        {
            return Err(Error::Bounds);
        }
        let x = usize::try_from(x).map_err(|_| Error::Bounds)?;
        let z = usize::try_from(z).map_err(|_| Error::Bounds)?;
        if self.columns {
            let offset = (x - 1) * self.depth + z - 1;
            return Ok(std::array::from_fn(|i| {
                offset + (i % 3) * self.depth + i / 3
            }));
        }
        let offset = x - 1 + (z - 1) * self.width;
        Ok(std::array::from_fn(|i| offset + i % 3 + i / 3 * self.width))
    }
}

pub(crate) fn resident_difficulty(value: fresh::Difficulty) -> spawn_traits::Difficulty {
    match value {
        fresh::Difficulty::Peaceful => spawn_traits::Difficulty::Peaceful,
        fresh::Difficulty::Easy => spawn_traits::Difficulty::Easy,
        fresh::Difficulty::Normal => spawn_traits::Difficulty::Normal,
        fresh::Difficulty::Hard => spawn_traits::Difficulty::Hard,
    }
}

fn structure_pass<'a>(
    data: &DataPack,
    source: &Terrain,
    tile: Option<&'a structures::Tile>,
    difficulty: spawn_traits::Difficulty,
) -> Result<Option<StructurePass<'a>>, Error> {
    let Some(tile) = tile else {
        return Ok(None);
    };
    Ok(Some(
        StructurePass::new(data, source, tile)?
            .with_monuments(data, source)?
            .with_strongholds(data, source)?
            .with_templates(data, source)?
            .with_difficulty(difficulty),
    ))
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
    pool: &mut Compute<'_>,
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
    let pool = match pool {
        Compute::Dedicated(pool) => pool,
        Compute::Shared(lane) => {
            let inputs: Vec<_> = items.collect();
            if inputs.len() != count {
                return Err(Error::Incomplete("shared phase inputs"));
            }
            let outputs = lane.ordered(inputs, init, |worker, input| {
                check(stop)?;
                execute(worker, input)
            })?;
            check(stop)?;
            return Ok(outputs);
        }
    };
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

/// Partial neighbors that a direct generation request must read or save.
/// The result excludes all full targets and has no duplicate positions.
///
/// # Errors
/// Rejects a selection exceeding 32 chunks per axis or its available border.
pub fn dependencies(plan: &ChunkPlan) -> Result<Vec<crabgen_anvil::ChunkPos>, Error> {
    let grid = Grid::new(plan)?;
    Ok(grid
        .support()
        .iter()
        .map(|&([x, z], _)| crabgen_anvil::ChunkPos::new(x, z))
        .collect())
}

pub(crate) fn validate_grid(plan: &ChunkPlan) -> Result<(), Error> {
    Grid::new(plan).map(|_| ())
}

impl Trial {
    /// Check the bounded grid before allocating any terrain.
    ///
    /// # Errors
    ///
    /// Rejects more than 32 chunks per axis or insufficient border space.
    pub fn validate_bounds(&self) -> Result<(), Error> {
        validate_grid(&self.plan)
    }

    /// Generate the trial in memory without reading or writing a save.
    /// Budget the resident area separately from transient pool reservations.
    /// Each worker requires up to 8 MiB in per-task reservations in addition
    /// to its reusable scratch. Cancel at chunk or individual center boundaries.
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
        let options = fresh::Options::default();
        self.generate(
            data,
            &mut Compute::Dedicated(pool),
            stop,
            None,
            (&options, resident_difficulty(options.difficulty)),
            |_| (),
        )
        .map(|(report, _)| report)
    }

    /// Select global spawn on the final blocks. Reject any missing linked
    /// structure placement before encoding. This method writes no files.
    ///
    /// # Errors
    ///
    /// Fails as [`Self::run`] or if a required spawn candidate is outside
    /// the target, a placement is missing or spawn inputs are invalid.
    pub fn with_spawn(
        &self,
        data: &DataPack,
        pool: &mut Pool,
        stop: &Cancellation,
        search: SpawnSearch,
        notify: impl FnMut(Phase),
    ) -> Result<(Report, spawn::Spawn), Error> {
        self.configured(
            data,
            &mut Compute::Dedicated(pool),
            stop,
            search,
            &fresh::Options::default(),
            notify,
        )
    }

    pub(crate) fn configured(
        &self,
        data: &DataPack,
        pool: &mut Compute<'_>,
        stop: &Cancellation,
        search: SpawnSearch,
        options: &fresh::Options,
        notify: impl FnMut(Phase),
    ) -> Result<(Report, spawn::Spawn), Error> {
        let (report, spawn) = self.generate(
            data,
            pool,
            stop,
            Some(search),
            (options, resident_difficulty(options.difficulty)),
            notify,
        )?;
        Ok((report, spawn.ok_or(Error::Incomplete("spawn"))?))
    }

    fn prepare<'a>(
        &self,
        data: &DataPack,
        source: &'a Terrain,
        grid: &Grid,
        flat: Option<flat::Flat>,
    ) -> Result<(Features<'a>, Option<structures::Tile>), Error> {
        let features = if flat.is_some() {
            Features::superflat(data, source)?
        } else {
            Features::new(data, source)?
        };
        let tile = if self.structures {
            let placements = placement::Placements::overworld(data)?;
            let geometry = if flat.is_some() {
                structures::Structures::superflat(data, source, &placements)?
            } else {
                structures::Structures::overworld(data, source, &placements)?
            };
            Some(geometry.tile(grid.first, grid.last)?)
        } else {
            None
        };
        Ok((features, tile))
    }

    pub(crate) fn generate(
        &self,
        data: &DataPack,
        pool: &mut Compute<'_>,
        stop: &Cancellation,
        search: Option<SpawnSearch>,
        (options, difficulty): (&fresh::Options, spawn_traits::Difficulty),
        mut notify: impl FnMut(Phase),
    ) -> Result<(Report, Option<spawn::Spawn>), Error> {
        let grid = Grid::new(&self.plan)?;
        notify(Phase::Prepare);
        check(stop)?;
        // Superflat reuses the registry tables and template placement context.
        // Its base terrain, spawn origin and quart biomes bypass noise entirely.
        let noise = self.preset.noise();
        let source = Terrain::with_preset(data, self.seed, noise.unwrap_or_default())?;
        let flat = noise
            .is_none()
            .then(|| flat::Flat::overworld(data, source.blocks(), source.biomes()))
            .transpose()?;
        let search = match (flat, search) {
            (Some(_), Some(SpawnSearch::Climate)) => Some(SpawnSearch::Near([0, 0])),
            _ => search,
        };
        let origin = grid.origin(data, &source, search)?;
        let (features, tile) = self.prepare(data, &source, &grid, flat)?;
        notify(Phase::Terrain);
        let mut chunks = grid.terrain(&source, &features, tile.as_ref(), flat, pool, stop)?;
        let mut pass = structure_pass(data, &source, tile.as_ref(), difficulty)?;
        let slots = grid.decorate(&mut chunks, &features, pass.as_mut(), stop, &mut notify)?;
        let missing = pass.as_ref().map_or_default(|p| p.missing().clone());
        if search.is_some()
            && let Some(id) = missing.first()
        {
            return Err(Error::Unplaced(id.clone()));
        }
        notify(Phase::Lighting);
        check(stop)?;
        let spawn = match search {
            Some(SpawnSearch::Exact(block)) => Some(spawn::Spawn {
                block,
                inspected: 0,
                fallback: false,
            }),
            _ => origin
                .map(|origin| {
                    grid.spawn(origin, &spawn::Rules::load(data, source.blocks())?, &chunks)
                })
                .transpose()?,
        };
        if options.bonus_chest {
            let at = spawn
                .as_ref()
                .ok_or(Error::Incomplete("bonus chest spawn"))?
                .block;
            grid.bonus(data, &source, &features, &mut chunks, at)?;
        }
        let context = Encoding {
            source: &source,
            grid: &grid,
            chunks: &chunks,
            flat,
            border: options.border.unwrap_or_default(),
            population: noise
                .filter(|_| options.rules.get("spawn_mobs") != Some(fresh::RuleValue::Bool(false)))
                .map(|_| population_rules::Rules::load(data, &source))
                .transpose()?,
            pass: pass.as_ref(),
            lights: light::Rules::load(data, source.blocks())?,
            points: poi::Rules::load(data, source.blocks())?,
        };
        let records = context.selected(&self.plan, pool, stop)?;
        notify(Phase::Neighbors);
        let support = context.neighbors(pool, stop)?;
        Ok((
            Report {
                prepared: chunks.len(),
                slots,
                missing,
                records,
                support,
            },
            spawn,
        ))
    }
}

struct Encoding<'a> {
    source: &'a Terrain,
    grid: &'a Grid,
    chunks: &'a [DecorationChunk],
    flat: Option<flat::Flat>,
    border: fresh::WorldBorder,
    population: Option<population_rules::Rules>,
    pass: Option<&'a StructurePass<'a>>,
    lights: light::Rules,
    points: poi::Rules,
}

impl Encoding<'_> {
    fn tag(&self, at: [i32; 2]) -> Result<crabgen_nbt::Compound, Error> {
        if let Some(pass) = self.pass {
            Ok(pass.saved_tag(at)?)
        } else {
            Ok(pieces::structures(at, &[])?)
        }
    }

    fn selected(
        &self,
        plan: &ChunkPlan,
        pool: &mut Compute<'_>,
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
                let lit = worker.overworld_at(
                    window.map(|chunk| chunk.terrain().blocks.as_slice()),
                    self.grid.light_window(at),
                )?;
                let population = self
                    .population
                    .as_ref()
                    .map(|rules| {
                        rules.plan_with_border(self.source, window[4], &lit, &|at| {
                            self.border.contains(at)
                        })
                    })
                    .transpose()?;
                record::encode(
                    self.source,
                    window[4],
                    record::Stage::Full(
                        &lit,
                        population
                            .as_ref()
                            .map_or(&[], |plan| plan.inhabitants.as_slice()),
                    ),
                    &self.points,
                    self.tag(at)?,
                )
            },
        )
    }

    fn neighbors(&self, pool: &mut Compute<'_>, stop: &Cancellation) -> Result<Vec<Record>, Error> {
        let support = self.grid.support();
        parallel(
            pool,
            stop,
            support.iter().copied(),
            support.len(),
            8 << 20,
            |_| None,
            |lights, (at, dependency)| self.neighbor(at, dependency, lights),
        )
    }

    fn neighbor<'a>(
        &'a self,
        at: [i32; 2],
        dependency: Dependency,
        lights: &mut Option<light::Worker<'a>>,
    ) -> Result<Record, Error> {
        use crate::{profile::Dimension::Overworld, save::proto};
        let light;
        let stage = match dependency {
            Dependency::InitializeLight => {
                let window = self.grid.neighbors(self.chunks, at)?;
                let worker = lights.get_or_insert_with(|| self.lights.worker());
                light = worker.overworld_at(
                    window.map(|chunk| chunk.terrain().blocks.as_slice()),
                    self.grid.light_window(at),
                )?;
                record::Stage::InitializeLight(&light)
            }
            Dependency::Terrain => record::Stage::Terrain(self.flat),
            Dependency::NoiseBiomes => {
                let mut sampler = self.source.biomes().sampler();
                let mut noise = Vec::with_capacity(24);
                for y in -4..20 {
                    noise.push(if let Some(flat) = self.flat {
                        [flat.biome(); 64]
                    } else {
                        sampler.noise_section([at[0], y, at[1]])?
                    });
                }
                let doc = proto::noise_biomes(Overworld, at, self.tag(at)?, &noise, |id| {
                    self.source.biomes().name(id)
                })?;
                return record::early(at, &doc);
            }
            Dependency::StructureStarts => {
                let starts = match self.pass {
                    Some(pass) => pass.saved_starts(at)?,
                    None => pieces::structures(at, &[])?,
                };
                return record::early(at, &proto::structure_starts(Overworld, at, starts)?);
            }
        };
        let chunk = self.grid.chunk(self.chunks, at)?;
        record::encode(self.source, chunk, stage, &self.points, self.tag(at)?)
    }
}

#[cfg(test)]
mod tests;
