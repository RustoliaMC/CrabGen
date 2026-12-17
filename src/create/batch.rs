//! Independent fresh saves on one CPU team with bounded admission.
//!
//! All destinations and caches are checked before the first reservation.
//! Each publication still uses exclusive creation, even if another process
//! has claimed a destination since validation. An individual failure after
//! dispatch does not roll back successful worlds.

use super::{Cancellation, DataPack, Path, PathBuf, benchmark, fmt, io};
use crabgen_scheduler::team::{Limits, Team, Work};
use std::{
    collections::BTreeSet,
    num::NonZeroUsize,
    sync::Arc,
    time::{Duration, Instant},
};

const MIB: u64 = 1 << 20;

/// Resource ceilings for a single batch. Reservations are estimates of
/// in-process use and do not enforce OS resident memory limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Shared CPU count, further capped by available parallelism.
    pub threads: NonZeroUsize,
    /// Concurrent worlds, capped by CPU count and reservations.
    pub jobs: NonZeroUsize,
    /// Estimated working sets admitted at once in MiB.
    pub memory_mib: NonZeroUsize,
    /// Parallel stage, verify and publish sections.
    pub writers: NonZeroUsize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            threads: benchmark::available_threads(),
            jobs: NonZeroUsize::new(2).unwrap_or(NonZeroUsize::MIN),
            memory_mib: NonZeroUsize::new(6144).unwrap_or(NonZeroUsize::MIN),
            writers: NonZeroUsize::MIN,
        }
    }
}

/// One or more independent creation requests, in submission order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Effective job inputs including resolved seeds.
    pub worlds: Vec<super::Request>,
    /// Limits shared by all worlds.
    pub budget: Budget,
}

/// Batch-wide validation or dispatch failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A cancellation signal is required for each world.
    #[error("Supply at least one world and one cancellation handle per world")]
    Count,
    /// Invalid path, settings or cache before dispatch.
    #[error("World {number}: {source}")]
    Input {
        /// One-based position.
        number: usize,
        /// Reason for failure.
        #[source]
        source: Box<super::Error>,
    },
    /// Two requests could claim the same new world.
    #[error("Duplicate world destination: {}",.0.display())]
    Duplicate(PathBuf),
    /// Registry reports are necessary for creation.
    #[error("World {0} requires the same 26.4 version cache with registry reports")]
    Cache(usize),
    /// Total memory cannot be represented in bytes.
    #[error("Memory budget is too large")]
    Budget,
    /// Unable to prepare or launch the shared team.
    #[error(transparent)]
    Team(#[from] crabgen_scheduler::Error),
}

/// Latest stage for a single world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// CPU or storage work.
    Running(super::Progress),
    /// Published and verified.
    Saved,
    /// Cancellation observed before publication.
    Cancelled,
    /// Individual failure, detailed in the final report.
    Failed,
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Running(stage) => stage.fmt(f),
            Self::Saved => f.write_str("Saved"),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

/// Terminal result. A failed job keeps its original typed error.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// Intended destination, including for cancelled worlds.
    pub world: PathBuf,
    /// Resolved numeric seed.
    pub seed: i64,
    /// Published result or reason for stopping.
    pub result: Result<super::Report, Arc<super::Error>>,
}

/// Completed run, including individual failures.
#[derive(Debug, Clone)]
pub struct Report {
    /// One outcome per world in submission order.
    pub outcomes: Vec<Outcome>,
    /// Shared CPU limit.
    pub workers: usize,
    /// Elapsed wall time including common preflight.
    pub elapsed: Duration,
}

impl Report {
    /// Count successful publications.
    #[must_use]
    pub fn saved(&self) -> usize {
        self.outcomes.iter().filter(|r| r.result.is_ok()).count()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, job) in self.outcomes.iter().enumerate() {
            write!(f, "World {}    ", index + 1)?;
            match &job.result {
                Ok(report) => writeln!(f, "{report}")?,
                Err(error) => {
                    writeln!(f, "{}    Seed {}    {error}", job.world.display(), job.seed)?;
                }
            }
        }
        write!(
            f,
            "Saved {}/{} worlds    {} shared workers    {:.3} s",
            self.saved(),
            self.outcomes.len(),
            self.workers,
            self.elapsed.as_secs_f64()
        )
    }
}

fn input(index: usize) -> impl FnOnce(super::Error) -> Error {
    move |source| Error::Input {
        number: index + 1,
        source: Box::new(source),
    }
}

fn destination(world: &Path) -> Result<PathBuf, super::Error> {
    let at = |source| super::Error::Io {
        path: world.to_owned(),
        source,
    };
    match world.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(at(e)),
        Ok(_) => return Err(super::Error::Exists(world.to_owned())),
    }
    let parent = world
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let root = parent.canonicalize().map_err(at)?;
    if !root.metadata().map_err(at)?.is_dir() {
        return Err(at(io::ErrorKind::NotADirectory.into()));
    }
    let name = world
        .file_name()
        .ok_or_else(|| at(io::ErrorKind::InvalidInput.into()))?;
    #[cfg(windows)]
    let name = name
        .to_str()
        .filter(|s| !s.ends_with(['.', ' ']) && !s.contains(':'))
        .ok_or_else(|| at(io::ErrorKind::InvalidInput.into()))?
        .to_uppercase();
    Ok(root.join(name))
}

// The bounded generator holds the full three-ring terrain grid and the
// serialized records from earlier dimensions until the last write.
fn estimate(job: &super::Request, workers: usize) -> Result<u64, super::Error> {
    let (trial, _) = job.validate()?;
    let grid = |plan: &super::ChunkPlan| {
        let width = u64::from(plan.x().end().abs_diff(*plan.x().start())) + 7;
        let height = u64::from(plan.z().end().abs_diff(*plan.z().start())) + 7;
        width * height
    };
    let mut mib = 512 + grid(&trial.plan);
    for (_, area) in job.additional() {
        mib += grid(&super::ChunkPlan::from(area));
    }
    u64::try_from(workers)
        .ok()
        .and_then(|n| n.checked_mul(32))
        .and_then(|scratch| mib.checked_add(scratch))
        .and_then(|sum| sum.checked_mul(MIB))
        .ok_or_else(|| super::decorated::Error::Bounds.into())
}

impl Request {
    fn limits(&self) -> Result<Limits, Error> {
        let budget = self.budget;
        let bytes = u64::try_from(budget.memory_mib.get())
            .ok()
            .and_then(|m| m.checked_mul(MIB))
            .ok_or(Error::Budget)?;
        Ok(Limits {
            workers: budget.threads.min(benchmark::available_threads()).get(),
            active: budget.jobs.get(),
            bytes,
            writers: budget.writers.get(),
        })
    }

    fn prepare(&self, limits: Limits) -> Result<Vec<Work<&super::Request>>, Error> {
        let mut destinations = BTreeSet::new();
        self.worlds
            .iter()
            .enumerate()
            .map(|(index, job)| {
                let workers = limits.workers.min(job.threads.get());
                let bytes = estimate(job, workers).map_err(input(index))?;
                if bytes > limits.bytes {
                    return Err(crabgen_scheduler::Error::Reservation {
                        job: index,
                        bytes,
                        limit: limits.bytes,
                    }
                    .into());
                }
                let path = destination(&job.world).map_err(input(index))?;
                if !destinations.insert(path) {
                    return Err(Error::Duplicate(job.world.clone()));
                }
                Ok(Work {
                    input: job,
                    bytes,
                    workers,
                })
            })
            .collect()
    }

    fn cache(&self) -> Result<DataPack, Error> {
        let mut paths = BTreeSet::new();
        let mut data: Option<DataPack> = None;
        for (index, job) in self.worlds.iter().enumerate() {
            if !paths.insert(&job.data) {
                continue;
            }
            let candidate = DataPack::open(&job.data).map_err(|e| input(index)(e.into()))?;
            if !candidate.has_reports()
                || data
                    .as_ref()
                    .is_some_and(|d| d.fingerprint() != candidate.fingerprint())
            {
                return Err(Error::Cache(index + 1));
            }
            data = Some(candidate);
        }
        data.ok_or(Error::Count)
    }

    /// Preflight inputs, run the admitted jobs and return ordered outcomes.
    /// Progress indices are zero-based. Use a clone of the same signal for
    /// every slot for whole-batch cancellation, or one signal per world.
    ///
    /// # Errors
    /// Rejects missing signals, conflicting paths, invalid settings or caches,
    /// over-budget requests and scheduler failures. After dispatch, check
    /// each individual outcome, including on cancellation.
    pub fn run(
        &self,
        stops: &[Cancellation],
        mut notify: impl FnMut(usize, State),
    ) -> Result<Report, Error> {
        let start = Instant::now();
        if self.worlds.is_empty() || stops.len() != self.worlds.len() {
            return Err(Error::Count);
        }
        let limits = self.limits()?;
        let jobs = self.prepare(limits)?;
        let data = self.cache()?;
        let results = Team::new(limits)?.run(
            jobs,
            |i, lane, job, send| {
                let result = job.execute(&stops[i], Some((lane, &data)), |stage| {
                    send(State::Running(stage));
                });
                send(match &result {
                    Ok(_) => State::Saved,
                    Err(super::Error::Cancelled) => State::Cancelled,
                    Err(_) => State::Failed,
                });
                result
            },
            &mut notify,
        )?;
        let outcomes = results
            .into_iter()
            .zip(&self.worlds)
            .enumerate()
            .map(|(index, (result, job))| {
                let outcome = match result {
                    Ok(inner) => inner,
                    Err(e) => {
                        notify(index, State::Failed);
                        Err(e.into())
                    }
                };
                Outcome {
                    world: job.world.clone(),
                    seed: job.seed,
                    result: outcome.map_err(Arc::new),
                }
            })
            .collect();
        Ok(Report {
            outcomes,
            workers: limits.workers,
            elapsed: start.elapsed(),
        })
    }
}
