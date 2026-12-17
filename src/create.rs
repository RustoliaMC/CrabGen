//! Experimental fresh-save creation for bounded Overworld squares.
//!
//! Generate and verify in a private staging directory. Reserve only new
//! destinations, then expose the primary level metadata last. Never attempt
//! to repair or extend a pre-existing world through this API.

mod storage;
#[cfg(test)]
mod tests;

use crate::{
    action::Square,
    benchmark,
    decorated::{self, Phase, SpawnSearch, Trial},
    profile::{Preset, WorldSettings},
    save::{self, Coverage, fresh},
};
use crabgen_data::DataPack;
use crabgen_scheduler::{Cancellation, Pool};
use std::{
    fmt, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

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
    /// True to start spawn search in the center chunk instead of using climate.
    pub spawn_at_center: bool,
    /// Square intersecting at most 32 chunks per axis.
    pub area: Square,
    /// Maximum worker count for parallel phases.
    pub threads: NonZeroUsize,
}

/// Current stage. Only a successful return from [`Request::run`] denotes a saved world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Reserve the destination, record the seed and verify offline inputs.
    Setup,
    /// Compute the world in memory.
    Generating(Phase),
    /// Write fresh region files and metadata.
    Writing,
    /// Read staged files back and verify coverage.
    Verifying,
    /// Final cancellation boundary before installing the verified files.
    Publishing,
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Setup => "Checking destination and inputs",
            Self::Generating(Phase::Prepare) => "Preparing world data and structures",
            Self::Generating(Phase::Terrain) => "Generating terrain",
            Self::Generating(Phase::Decoration { done, total }) => {
                return write!(f, "Decorating row {} of {total}", done + 1);
            }
            Self::Generating(Phase::Lighting) => "Selecting spawn, lighting and populating",
            Self::Generating(Phase::Neighbors) => "Encoding neighboring chunks",
            Self::Writing => "Writing staged files",
            Self::Verifying => "Verifying saved records",
            Self::Publishing => "Publishing world",
        };
        f.write_str(text)
    }
}

/// A verified, published fresh save.
#[derive(Debug, Clone)]
pub struct Report {
    /// New world directory.
    pub world: PathBuf,
    /// Effective settings.
    pub settings: WorldSettings,
    /// Global spawn X, Y, Z in blocks.
    pub spawn: [i32; 3],
    /// Full target records only.
    pub coverage: Coverage,
    /// Additional partial terrain records.
    pub neighbors: usize,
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

impl Request {
    /// Validate selection, display name and available dependency space without I/O.
    ///
    /// # Errors
    ///
    /// Rejects invalid names and squares outside the bounded generator.
    pub fn validate(&self) -> Result<(Trial, WorldSettings), Error> {
        let trial = Trial {
            plan: self.area.plan()?,
            seed: self.seed,
            preset: self.preset,
            structures: self.structures,
        };
        trial.validate_bounds()?;
        let settings = WorldSettings {
            preset: self.preset,
            structures: self.structures,
            ..WorldSettings::normal(self.seed)
        };
        if !fresh::valid_name(&self.name) {
            return Err(fresh::Error::InvalidName.into());
        }
        Ok((trial, settings))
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
    pub fn run(
        &self,
        stop: &Cancellation,
        mut notify: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let start = Instant::now();
        check(stop)?;
        let (trial, settings) = self.validate()?;
        notify(Progress::Setup);
        check(stop)?;
        storage::reserve(&self.world, &trial, |stage| {
            let data = DataPack::open(&self.data)?;
            let threads = self.threads.min(benchmark::available_threads()).get();
            let bytes = u64::try_from(threads)
                .ok()
                .and_then(|n| n.checked_mul(8 << 20))
                .ok_or(decorated::Error::Bounds)?;
            let mut pool = Pool::new(threads, 1, bytes)?;
            let search = if self.spawn_at_center {
                SpawnSearch::Near(self.area.center)
            } else {
                SpawnSearch::Climate
            };
            let result = trial.with_spawn(&data, &mut pool, stop, search, |p| {
                notify(Progress::Generating(p));
            });
            let (generated, spawn) = match result {
                Err(decorated::Error::Cancelled) => return Err(Error::Cancelled),
                result => result?,
            };
            let metadata = fresh::metadata(settings, &self.name, spawn.block)?;
            let coverage = self.save(stage, &trial, &generated, &metadata, stop, &mut notify)?;
            Ok(Report {
                world: self.world.clone(),
                settings,
                spawn: spawn.block,
                coverage,
                neighbors: generated.support.len(),
                threads,
                elapsed: start.elapsed(),
            })
        })
    }

    fn save(
        &self,
        stage: &Path,
        trial: &Trial,
        generated: &decorated::Report,
        metadata: &save::Metadata,
        stop: &Cancellation,
        notify: &mut impl FnMut(Progress),
    ) -> Result<Coverage, Error> {
        notify(Progress::Writing);
        check(stop)?;
        let mut files = storage::write(stage, generated, metadata, stop)?;
        notify(Progress::Verifying);
        files.compare(stage, stop)?;
        let coverage = save::visit_records(stage, metadata.settings, &trial.plan, |_| check(stop))?;
        notify(Progress::Publishing);
        check(stop)?;
        files.publish(stage, &self.world)?;
        Ok(coverage)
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
        write!(
            f,
            "{} workers    {:.3} s",
            self.threads,
            self.elapsed.as_secs_f64()
        )?;
        Ok(())
    }
}
