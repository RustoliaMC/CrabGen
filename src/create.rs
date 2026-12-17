//! Experimental fresh-save creation for bounded dimension selections.
//!
//! Generate and verify in a private staging directory. Reserve only new
//! destinations, then expose the primary level metadata last. Never attempt
//! to repair or extend a pre-existing world through this API.

pub mod batch;
pub mod spool;
mod storage;
#[cfg(test)]
mod tests;

use crate::{
    ChunkPlan, benchmark,
    decorated::{self, Compute, Phase, SpawnSearch, Trial},
    profile::{Dimension, Preset, WorldSettings},
    save::{self, Coverage, fresh},
    selection::Selection,
};
use crabgen_data::DataPack;
use crabgen_scheduler::{Cancellation, Pool, team::Lane};
use std::{
    fmt, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How to determine the global Overworld spawn.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Spawn {
    /// Use the preset's normal spawn search.
    #[default]
    Default,
    /// Start the search in the chunk containing the selection center.
    Center,
    /// Use these exact block coordinates without surface adjustment.
    Exact([i32; 3]),
}

/// One new Java 26.4 world. The caller resolves random seeds once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Previously absent directory under an existing parent.
    pub world: PathBuf,
    /// Display name in level metadata.
    pub name: String,
    /// Local 26.4 cache with registry reports.
    pub data: PathBuf,
    /// Signed 64-bit world seed.
    pub seed: i64,
    /// Stock Overworld generator for this save.
    pub preset: Preset,
    /// Generate structure starts and placement.
    pub structures: bool,
    /// Global spawn policy.
    pub spawn: Spawn,
    /// Validated game rules, difficulty, bonus chest and world border.
    pub options: Box<fresh::Options>,
    /// Overworld selection, intersecting at most 32 chunks per axis.
    pub area: Selection,
    /// Optional independent area in Nether block coordinates.
    pub nether: Option<Selection>,
    /// Optional independent area in End block coordinates.
    pub end: Option<Selection>,
    /// Maximum worker count for parallel phases.
    pub threads: NonZeroUsize,
}

/// Current stage. Only a successful return from [`Request::run`] denotes a saved world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Reserve the destination, record the seed and verify offline inputs.
    Setup,
    /// Compute the world in memory.
    Generating(Dimension, Phase),
    /// Write fresh region files and metadata.
    Writing,
    /// Read staged files back and verify coverage.
    Verifying,
    /// Final cancellation boundary before installing the verified files.
    Publishing,
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Generating(dimension, _) = self {
            write!(f, "{} · ", dimension.label())?;
        }
        let text = match self {
            Self::Setup => "Checking destination and inputs",
            Self::Generating(_, Phase::Prepare) => "Preparing world data and structures",
            Self::Generating(_, Phase::Terrain) => "Generating terrain",
            Self::Generating(_, Phase::Decoration { done, total }) => {
                return write!(f, "Decorating column {} of {total}", done + 1);
            }
            Self::Generating(Dimension::Overworld, Phase::Lighting) => {
                "Selecting spawn, lighting and populating"
            }
            Self::Generating(_, Phase::Lighting) => "Lighting and encoding",
            Self::Generating(_, Phase::Neighbors) => "Encoding neighboring chunks",
            Self::Writing => "Writing staged files",
            Self::Verifying => "Verifying saved records",
            Self::Publishing => "Publishing world",
        };
        f.write_str(text)
    }
}

/// Readback of an additional requested dimension.
#[derive(Debug, Clone)]
pub struct DimensionReport {
    /// Store that was verified.
    pub dimension: Dimension,
    /// Actual dimension-local selection.
    pub area: Selection,
    /// Verified full target records.
    pub coverage: Coverage,
    /// Generated partial records outside the target.
    pub neighbors: usize,
}

struct Generated {
    dimension: Dimension,
    area: Selection,
    plan: ChunkPlan,
    report: decorated::Report,
}

/// A verified, published fresh save.
#[derive(Debug, Clone)]
pub struct Report {
    /// New world directory.
    pub world: PathBuf,
    /// Overworld selection prepared for this save.
    pub area: Selection,
    /// Effective settings.
    pub settings: WorldSettings,
    /// Global spawn X, Y, Z in blocks.
    pub spawn: [i32; 3],
    /// Full target records only.
    pub coverage: Coverage,
    /// Additional partial terrain records.
    pub neighbors: usize,
    /// Additional selections in Nether, End order.
    pub additional: Vec<DimensionReport>,
    /// Actual CPU limit.
    pub threads: usize,
    /// Time including preparation and readback.
    pub elapsed: Duration,
}

/// Reasons to stop before publishing a new world.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Never adopt an existing file, directory or symlink.
    #[error("Destination already exists: {}. Choose a new directory", .0.display())]
    Exists(PathBuf),
    /// Invalid side or center.
    #[error(transparent)]
    Plan(#[from] crate::PlanError),
    /// Failed validation of level metadata.
    #[error(transparent)]
    Metadata(#[from] fresh::Error),
    /// Missing or invalid verified version cache.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Cannot establish a worker budget.
    #[error(transparent)]
    Pool(#[from] crabgen_scheduler::Error),
    /// The generation could not finish.
    #[error(transparent)]
    Generation(#[from] decorated::Error),
    /// Failed to create or commit a file.
    #[error("{}: {source}", path.display())]
    Io {
        /// Affected output path.
        path: PathBuf,
        /// Underlying failure.
        source: io::Error,
    },
    /// Cannot encode a level document.
    #[error(transparent)]
    Nbt(#[from] crabgen_nbt::Error),
    /// Region write or read failure.
    #[error(transparent)]
    Region(#[from] crabgen_anvil::Error),
    /// Failed the stopped-save verification.
    #[error(transparent)]
    Save(#[from] save::SaveError),
    /// A game settings document failed readback.
    #[error("Staged metadata {} failed readback", .0.display())]
    MetadataMismatch(PathBuf),
    /// A record differed after being written.
    #[error("Staged {store:?} record {position:?} failed readback")]
    Mismatch {
        /// Physical store.
        store: save::Store,
        /// Absolute chunk X and Z.
        position: [i32; 2],
    },
    /// Cancellation reached before publication.
    #[error("Creation cancelled")]
    Cancelled,
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn standalone_pool(threads: usize) -> Result<Pool, Error> {
    let bytes = u64::try_from(threads)
        .ok()
        .and_then(|n| n.checked_mul(8 << 20))
        .ok_or(decorated::Error::Bounds)?;
    Ok(Pool::new(threads, 1, bytes)?)
}

impl Request {
    /// Validate selection, display name and available dependency space without I/O.
    ///
    /// # Errors
    ///
    /// Rejects invalid names and selections outside the bounded generator.
    pub fn validate(&self) -> Result<(Trial, WorldSettings), Error> {
        let trial = Trial {
            plan: ChunkPlan::from(self.area),
            seed: self.seed,
            preset: self.preset,
            structures: self.structures,
        };
        trial.validate_bounds()?;
        for (_, region) in self.additional() {
            decorated::validate_grid(&ChunkPlan::from(region))?;
        }
        let settings = WorldSettings {
            preset: self.preset,
            structures: self.structures,
            ..WorldSettings::normal(self.seed)
        };
        self.options.validate()?;
        if let Spawn::Exact(block @ [x, _, z]) = self.spawn {
            if !trial
                .plan
                .contains(crabgen_anvil::ChunkPos::new(x >> 4, z >> 4))
            {
                return Err(decorated::Error::SpawnOutside([x >> 4, z >> 4]).into());
            }
            fresh::metadata_with_options(settings, &self.name, block, &self.options)?;
        }
        if !fresh::valid_name(&self.name) {
            return Err(fresh::Error::InvalidName.into());
        }
        Ok((trial, settings))
    }

    fn additional(&self) -> impl Iterator<Item = (Dimension, Selection)> {
        [(Dimension::Nether, self.nether), (Dimension::End, self.end)]
            .into_iter()
            .filter_map(|(dim, area)| area.map(|a| (dim, a)))
    }

    /// Create a new world, verifying all records before publishing `level.dat`.
    /// The parent must exist on a local filesystem supporting hard links.
    /// If a process is killed or publication fails, incomplete files may
    /// remain without level metadata. Never reuse such a directory.
    ///
    /// # Errors
    ///
    /// Rejects conflicting destinations, invalid data, unsupported generation
    /// paths, cancellation before publication, I/O and verification errors.
    pub fn run(&self, stop: &Cancellation, notify: impl FnMut(Progress)) -> Result<Report, Error> {
        self.execute(stop, None, notify)
    }

    fn execute(
        &self,
        stop: &Cancellation,
        shared: Option<(&Lane<'_>, &DataPack)>,
        mut notify: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let start = Instant::now();
        check(stop)?;
        let (trial, settings) = self.validate()?;
        notify(Progress::Setup);
        check(stop)?;
        storage::reserve(&self.world, &trial, |stage| {
            let (local, mut dedicated);
            let (data, threads, mut pool) = if let Some((lane, data)) = shared {
                (data, lane.workers(), Compute::Shared(lane))
            } else {
                local = DataPack::open(&self.data)?;
                let threads = self.threads.min(benchmark::available_threads()).get();
                dedicated = standalone_pool(threads)?;
                (&local, threads, Compute::Dedicated(&mut dedicated))
            };
            let search = match self.spawn {
                Spawn::Default => SpawnSearch::Climate,
                Spawn::Center => SpawnSearch::Near(self.area.center()),
                Spawn::Exact(block) => SpawnSearch::Exact(block),
            };
            let result = trial.configured(data, &mut pool, stop, search, &self.options, |p| {
                notify(Progress::Generating(Dimension::Overworld, p));
            });
            let (generated, spawn) = match result {
                Err(decorated::Error::Cancelled) => return Err(Error::Cancelled),
                result => result?,
            };
            let metadata =
                fresh::metadata_with_options(settings, &self.name, spawn.block, &self.options)?;
            let mut output = vec![Generated {
                dimension: Dimension::Overworld,
                area: self.area,
                plan: trial.plan.clone(),
                report: generated,
            }];
            for (dimension, area) in self.additional() {
                let plan = ChunkPlan::from(area);
                let report = match decorated::generate_dimension(
                    data,
                    (
                        settings,
                        decorated::resident_difficulty(self.options.difficulty),
                    ),
                    dimension,
                    &plan,
                    &mut pool,
                    stop,
                    |phase| notify(Progress::Generating(dimension, phase)),
                ) {
                    Err(decorated::Error::Cancelled) => return Err(Error::Cancelled),
                    other => other?,
                };
                output.push(Generated {
                    dimension,
                    area,
                    plan,
                    report,
                });
            }
            let mut write = || self.save(stage, &output, &metadata, stop, &mut notify);
            let mut reports = match shared {
                Some((lane, _)) => lane.write(write),
                None => write(),
            }?
            .into_iter();
            let overworld = reports
                .next()
                .ok_or(decorated::Error::Incomplete("Overworld readback"))?;
            Ok(Report {
                world: self.world.clone(),
                area: self.area,
                settings,
                spawn: spawn.block,
                coverage: overworld.coverage,
                neighbors: overworld.neighbors,
                additional: reports.collect(),
                threads,
                elapsed: start.elapsed(),
            })
        })
    }

    fn save(
        &self,
        stage: &Path,
        generated: &[Generated],
        metadata: &save::Metadata,
        stop: &Cancellation,
        notify: &mut impl FnMut(Progress),
    ) -> Result<Vec<DimensionReport>, Error> {
        notify(Progress::Writing);
        check(stop)?;
        let mut files = storage::write(
            stage,
            generated.iter().map(|item| (item.dimension, &item.report)),
            metadata,
            &self.options,
            stop,
        )?;
        notify(Progress::Verifying);
        files.compare(stage, stop)?;
        let mut reports = Vec::new();
        for item in generated {
            let coverage = save::visit_dimension(
                stage,
                metadata.settings,
                item.dimension,
                &item.plan,
                |_| check(stop),
            )?;
            reports.push(DimensionReport {
                dimension: item.dimension,
                area: item.area,
                coverage,
                neighbors: item.report.support.len(),
            });
        }
        notify(Progress::Publishing);
        check(stop)?;
        files.publish(stage, &self.world)?;
        Ok(reports)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "Created experimental Java 26.4 save at {}",
            self.world.display()
        )?;
        writeln!(
            f,
            "Seed {}    Spawn {:?}    Structures {}    Overworld preset {}",
            self.settings.seed, self.spawn, self.settings.structures, self.settings.preset
        )?;
        writeln!(
            f,
            "{} full chunks verified    {} supporting chunks",
            self.coverage.terrain, self.neighbors
        )?;
        for report in &self.additional {
            writeln!(
                f,
                "{}    {} full chunks verified    {} supporting chunks",
                report.dimension.label(),
                report.coverage.terrain,
                report.neighbors
            )?;
        }
        write!(
            f,
            "{} worker{}    {:.3} s",
            self.threads,
            if self.threads == 1 { "" } else { "s" },
            self.elapsed.as_secs_f64()
        )?;
        Ok(())
    }
}
