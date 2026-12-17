//! Synchronous, typed application actions shared by the desktop and CLI.
//!
//! The caller owns the coordinator thread and decides how to present results.
//! A request contains only resolved seeds. Replaying it never draws new seeds.

pub mod inspection;
pub mod maintenance;
pub mod selection;

use crate::{
    ChunkPlan, PlanError, benchmark, create,
    profile::{Dimension, Preset, VERSIONS, WorldSettings},
    save,
};
use std::{fmt, num::NonZeroUsize, path::PathBuf};

pub use crabgen_scheduler::Cancellation;

/// Block coordinates in the selected dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Square {
    /// Full side length in blocks.
    pub side: u32,
    /// Center X and Z in blocks.
    pub center: [i32; 2],
}

impl Square {
    /// Compute the inclusive chunk ranges without accessing the filesystem.
    ///
    /// # Errors
    ///
    /// Rejects empty selections and positions beyond the world limit.
    pub fn plan(self) -> Result<ChunkPlan, PlanError> {
        ChunkPlan::square(self.side, self.center[0], self.center[1])
    }
}

/// Consecutive X ranges in increasing Z and X order within one region.
fn ranges(
    region: crabgen_anvil::RegionPos,
    rows: &[u32; 32],
) -> impl Iterator<Item = (i32, i32, i32)> {
    let x = region.x() * 32;
    (region.z() * 32..).zip(rows).flat_map(move |(z, &row)| {
        let mut bits = row;
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let first = bits.trailing_zeros();
            let last = first + (bits >> first).trailing_ones() - 1;
            bits &= !(u32::MAX >> (31 - last));
            Some((z, x + first.cast_signed(), x + last.cast_signed()))
        })
    })
}

/// One offline request. Maintenance writes require explicit confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Resolve shape geometry, optionally reading a stopped world.
    Selection(selection::Request),
    /// Calculate coverage, optionally including world settings.
    Plan {
        /// Requested block area.
        area: Square,
        /// Resolved world and dimension for a seeded plan.
        world: Option<(WorldSettings, Dimension)>,
    },
    /// Create a new experimental save.
    Create(create::Request),
    /// Create several independent saves within one worker and writer budget.
    Batch(create::batch::Request),
    /// Measure carved terrain in a batch of normal Overworlds.
    Benchmark {
        /// Same requested block area for each world.
        area: Square,
        /// Local 26.4 cache with reports.
        data: PathBuf,
        /// Resolved signed seeds, in submission order.
        seeds: Vec<i64>,
        /// Combined CPU limit.
        threads: NonZeroUsize,
    },
    /// Inspect metadata in a stopped world.
    Inspect(PathBuf),
    /// Read-only inventory or selection scan of stopped world records.
    Inspection(inspection::Request),
    /// Preview, confirm or recover maintenance on a stopped world.
    Maintenance(maintenance::Request),
    /// Validate selected records against a 26.4 dimension profile.
    Verify {
        /// Requested block area.
        area: crate::selection::Selection,
        /// Stopped world directory.
        world: PathBuf,
        /// Expected signed seed.
        seed: i64,
        /// Dimension to read in its native block coordinates.
        dimension: Dimension,
        /// Expected Overworld generator.
        preset: Preset,
        /// Whether the world was created with structures enabled.
        structures: bool,
    },
    /// Summarize available profiles.
    Versions,
}

/// Progress is transient. Only a successful creation report confirms publication.
#[derive(Debug, Clone, Copy)]
pub enum Progress {
    /// Phase of the fresh-save workflow.
    Create(create::Progress),
    /// Progress in one member of a batch, with its zero-based index.
    Batch(usize, create::batch::State),
    /// Aggregate in-memory terrain progress.
    Benchmark(benchmark::Progress),
    /// Stopped-world maintenance phase or committed progress.
    Maintenance(maintenance::Stage),
    /// Read-only scan of a dimension in a stopped save.
    Inspection {
        /// Dimension currently being inspected.
        dimension: Dimension,
        /// Relevant files encountered so far.
        regions: u64,
        /// Structurally valid full terrain chunks.
        full: u64,
        /// Recognized earlier generation stages.
        partial: u64,
    },
    /// Read-only verification of required terrain slots.
    Verify {
        /// Full terrain records read and validated so far.
        terrain: u64,
        /// Number of selected chunks.
        total: u64,
    },
}

/// A completed action. Batch reports retain failed and cancelled outcomes.
#[derive(Debug, Clone)]
pub enum Report {
    /// Resolved shape plan and optional existing terrain counts.
    Selection(selection::Report),
    /// Coverage and requested world settings.
    Plan {
        /// Original block area.
        area: Square,
        /// Intersecting chunks.
        chunks: ChunkPlan,
        /// World and dimension if requested.
        world: Option<(WorldSettings, Dimension)>,
    },
    /// New world and verified coverage.
    Created(create::Report),
    /// Batch outcomes, in submission order.
    Batch(create::batch::Report),
    /// Combined throughput and per-seed diagnostics in submission order.
    Benchmark(Vec<i64>, benchmark::Report),
    /// Metadata of the stopped world.
    Inspect(WorldSettings),
    /// Metadata, record totals and limited diagnostics.
    Inspection(Box<inspection::Report>),
    /// Dry-run preview, committed progress or recovery status.
    Maintenance(Box<maintenance::Report>),
    /// Counts of successfully validated records.
    Verify(Dimension, save::Coverage),
    /// Supported game profiles in this build.
    Versions,
}

/// Validation, input and execution errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid shape or anchor.
    #[error(transparent)]
    Selection(#[from] crate::selection::Error),
    /// Invalid block selection.
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// Error loading the cache, preparing or generating terrain.
    #[error(transparent)]
    Benchmark(#[from] benchmark::Error),
    /// Fresh world creation failed.
    #[error(transparent)]
    Create(#[from] create::Error),
    /// Batch-wide validation or launch failure.
    #[error(transparent)]
    Batch(#[from] create::batch::Error),
    /// Invalid or unreadable world.
    #[error(transparent)]
    Save(#[from] save::SaveError),
    /// Detailed read-only inspection could not finish.
    #[error(transparent)]
    Inspection(#[from] save::inspect::Error),
    /// Maintenance failed or confirmation is stale.
    #[error(transparent)]
    Maintenance(#[from] save::maintenance::Error),
    /// Expansion preflight or generation failed.
    #[error(transparent)]
    Expansion(#[from] crate::expand::Error),
    /// The expansion checkpoint could not be inspected or recovered.
    #[error(transparent)]
    ExpansionRecovery(#[from] save::expansion::Error),
    /// A preview page is beyond the available region groups.
    #[error("Choose a maintenance page from 1 through {pages}")]
    Page {
        /// Total pages in this preview.
        pages: usize,
    },
    /// User stopped the operation.
    #[error("Operation cancelled")]
    Cancelled,
}

impl Request {
    /// Run an action on the calling thread, sharing cancellation and progress
    /// with its interface. The benchmark uses a bounded pool for CPU work.
    ///
    /// # Errors
    ///
    /// Fails on invalid bounds, cancellation, unreadable or incompatible
    /// input data, or a worker failure.
    pub fn run(
        self,
        stop: &Cancellation,
        mut publish: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        let result = match self {
            Self::Selection(job) => Report::Selection(job.run(stop)?),
            Self::Plan { area, world } => {
                let chunks = if let Some((settings, dimension)) = world {
                    let [x, z] = area.center;
                    settings.square(dimension, area.side, x, z)?.chunks
                } else {
                    area.plan()?
                };
                Report::Plan {
                    area,
                    chunks,
                    world,
                }
            }
            Self::Benchmark {
                area,
                data,
                seeds,
                threads,
            } => {
                let request = benchmark::Request {
                    data,
                    seeds,
                    plan: area.plan()?,
                    threads,
                };
                let report = match request.run(stop, |p| publish(Progress::Benchmark(p))) {
                    Err(benchmark::Error::Cancelled) => return Err(Error::Cancelled),
                    other => other?,
                };
                Report::Benchmark(request.seeds, report)
            }
            Self::Batch(request) => {
                let signals = vec![stop.clone(); request.worlds.len()];
                return Ok(Report::Batch(
                    request.run(&signals, |i, s| publish(Progress::Batch(i, s)))?,
                ));
            }
            Self::Create(request) => {
                // Once publication succeeds, a late cancel cannot undo it.
                return match request.run(stop, |p| publish(Progress::Create(p))) {
                    Ok(report) => Ok(Report::Created(report)),
                    Err(create::Error::Cancelled) => Err(Error::Cancelled),
                    Err(error) => Err(error.into()),
                };
            }
            Self::Inspect(world) => Report::Inspect(save::inspect(&world)?.settings),
            // A late cancellation must not hide already committed groups.
            Self::Maintenance(request) => return request.run(stop, publish),
            Self::Inspection(request) => match request.run(stop, publish) {
                Err(Error::Inspection(save::inspect::Error::Cancelled)) => {
                    return Err(Error::Cancelled);
                }
                result => Report::Inspection(Box::new(result?)),
            },
            Self::Verify {
                area,
                world,
                seed,
                dimension,
                preset,
                structures,
            } => {
                let settings = WorldSettings {
                    preset,
                    structures,
                    ..WorldSettings::normal(seed)
                };
                verify(&world, settings, dimension, area, stop, publish)?
            }
            Self::Versions => Report::Versions,
        };
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(result)
    }
}

fn verify(
    world: &std::path::Path,
    settings: WorldSettings,
    dimension: Dimension,
    area: crate::selection::Selection,
    stop: &Cancellation,
    mut publish: impl FnMut(Progress),
) -> Result<Report, Error> {
    let plan = ChunkPlan::from(area);
    let total = plan.chunk_count();
    let mut terrain = 0;
    let counts = save::visit_dimension(world, settings, dimension, &plan, |record| {
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        if record.store == save::Store::Terrain {
            terrain += 1;
            publish(Progress::Verify { terrain, total });
        }
        Ok(())
    })?;
    Ok(Report::Verify(dimension, counts))
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plan {
                area,
                chunks,
                world,
            } => {
                let Square {
                    side,
                    center: [x, z],
                } = area;
                writeln!(f, "{side} × {side} blocks centered at ({x}, {z})")?;
                writeln!(f, "Chunk X {:?}    Chunk Z {:?}", chunks.x(), chunks.z())?;
                write!(f, "{} chunks", chunks.chunk_count())?;
                if let Some((settings, dimension)) = world {
                    write!(
                        f,
                        "\nJava {} (DataVersion {})",
                        settings.version,
                        settings.version.data_version()
                    )?;
                    write!(f, "\nSeed {}    Dimension {dimension}", settings.seed)?;
                    write!(
                        f,
                        "\nOverworld preset {}    Structures {}",
                        settings.preset, settings.structures
                    )?;
                }
            }
            Self::Selection(report) => report.fmt(f)?,
            Self::Inspection(report) => report.fmt(f)?,
            Self::Maintenance(report) => report.fmt(f)?,
            Self::Benchmark(seeds, report) => format_benchmark(f, seeds, report)?,
            Self::Created(report) => report.fmt(f)?,
            Self::Batch(report) => report.fmt(f)?,
            Self::Inspect(settings) => {
                writeln!(
                    f,
                    "Java {} (DataVersion {})",
                    settings.version,
                    settings.version.data_version()
                )?;
                write!(
                    f,
                    "Seed {}    Overworld preset {}    Structures {}",
                    settings.seed, settings.preset, settings.structures
                )?;
            }
            Self::Verify(dimension, counts) => {
                write!(
                    f,
                    "Verified {} full {} chunks, {} entity records and {} POI records",
                    counts.terrain,
                    dimension.label(),
                    counts.entities,
                    counts.poi
                )?;
            }
            Self::Versions => {
                for (index, version) in VERSIONS.iter().enumerate() {
                    if index != 0 {
                        writeln!(f)?;
                    }
                    write!(
                        f,
                        "Java {version} (DataVersion {})    plan and create experimental selections in all dimensions, benchmark normal Overworld terrain, inspect, verify, trim and compact saves",
                        version.data_version()
                    )?;
                }
            }
        }
        Ok(())
    }
}

fn format_benchmark(
    f: &mut fmt::Formatter<'_>,
    seeds: &[i64],
    report: &benchmark::Report,
) -> fmt::Result {
    writeln!(
        f,
        "Java 26.4 normal Overworld terrain and checksum    {} workers",
        report.threads
    )?;
    write!(
        f,
        "Setup {:.3} s    {} chunks in {:.3} s    {:.2} chunks/s",
        report.preparation.as_secs_f64(),
        report.progress.completed,
        report.progress.elapsed.as_secs_f64(),
        report.progress.rate()
    )?;
    for (seed, digest) in seeds.iter().zip(&report.checksums) {
        write!(f, "\nSeed {seed}    {digest}")?;
    }
    Ok(())
}
