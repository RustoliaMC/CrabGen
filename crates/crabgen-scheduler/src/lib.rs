//! Scoped CPU workers for independent ready tasks across worlds.
//!
//! Job iterators stay with the coordinator. Each worker owns its scratch
//! space, and at most one result per worker waits for the consumer. A task
//! is charged from dispatch through consumption. No execution order is
//! implied by delivery order. Keep conflicting writes outside this pool.
//!
//! ```
//! use crabgen_scheduler::{Job, Pool, Outcome};
//!
//! let mut pool = Pool::new(4, 2, 4096)?;
//! let jobs = vec![Job::new(0..10, 512)?, Job::new(10..15, 512)?];
//! let mut sums = [0; 2];
//! let report = pool.run(jobs, |_| (), |_, task| Ok::<_, ()>(task.item), |id, n| {
//!     sums[id.job] += n;
//!     Ok(())
//! })?;
//! assert_eq!(sums, [45, 60]);
//! assert_eq!(report.jobs[0].outcome, Outcome::Completed);
//! # Ok::<(), crabgen_scheduler::Error>(())
//! ```

mod dispatch;
pub mod team;
mod workers;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Invalid scheduling configuration or failure of the shared executor.
/// Ordinary task and consumer errors are returned with the individual job.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The pool must have workers, job slots and a memory budget.
    #[error("Worker, active job, writer and memory limits must be positive")]
    EmptyPool,
    /// Per-task memory, CPU cap and relative weight must be positive.
    #[error("Task reservation, worker cap and job weight must be positive")]
    InvalidJob,
    /// This job cannot run even with the whole pool available.
    #[error("Job {job} reserves {bytes} bytes, exceeding the {limit}-byte budget")]
    Reservation {
        /// Zero-based job index in this run.
        job: usize,
        /// Declared cost of one task.
        bytes: u64,
        /// Managed memory for in-flight tasks.
        limit: u64,
    },
    /// No additional worker could be created.
    #[error("Failed to start worker {worker}")]
    Launch {
        /// Zero-based worker index.
        worker: usize,
        /// Operating system error.
        #[source]
        source: std::io::Error,
    },
    /// The shared worker group could not start.
    #[error("Failed to start shared worker group")]
    TeamLaunch(#[source] Box<rayon_core::ThreadPoolBuildError>),
    /// A worker exited unexpectedly. Stop dispatching and join the pool.
    #[error("CPU worker stopped unexpectedly")]
    WorkerStopped,
    /// Too many tasks for the per-run sequence space.
    #[error("Task sequence exhausted")]
    Exhausted,
}

/// Cloneable, one-way cancellation signal for a single job.
#[derive(Debug, Default, Clone)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    /// Stop admitting new tasks and discard results still in flight.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Check between expensive steps to bound cancellation latency.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// A lazy stream of independent inputs with its own admission limits.
#[derive(Debug)]
pub struct Job<I> {
    items: I,
    bytes: u64,
    workers: usize,
    weight: u8,
    stop: Cancellation,
}

impl<I: Iterator> Job<I> {
    /// Use equal weight and allow all workers on this job. The reservation
    /// covers one input, transient allocations and result through delivery.
    ///
    /// # Errors
    ///
    /// Rejects zero-byte reservations.
    pub fn new(items: I, bytes: u64) -> Result<Self, Error> {
        if bytes == 0 {
            return Err(Error::InvalidJob);
        }
        Ok(Self {
            items,
            bytes,
            workers: usize::MAX,
            weight: 1,
            stop: Cancellation::default(),
        })
    }

    /// Set a CPU limit and the number of starts per weighted round.
    ///
    /// # Errors
    ///
    /// Rejects a zero CPU limit or weight.
    pub fn with_limits(mut self, workers: usize, weight: u8) -> Result<Self, Error> {
        if workers == 0 || weight == 0 {
            return Err(Error::InvalidJob);
        }
        self.workers = workers;
        self.weight = weight;
        Ok(self)
    }

    /// Obtain the signal before transferring this job to a run.
    #[must_use]
    pub fn cancellation(&self) -> Cancellation {
        self.stop.clone()
    }
}

/// Stable task identity within one invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    /// Index into the submitted job list.
    pub job: usize,
    /// Position in that job's input stream, starting at zero.
    pub sequence: u64,
}

/// Input and cooperative stop signal for a dispatched task.
#[derive(Debug)]
pub struct Task<T> {
    /// Identity independent of the physical worker.
    pub id: Id,
    /// Owned task input.
    pub item: T,
    /// Stops on explicit cancellation or a sibling failure in this job.
    pub stop: Cancellation,
}

/// Why a job left the ready queue.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome<E> {
    /// Every input was accepted by the consumer.
    Completed,
    /// The job was cancelled before all results were accepted.
    Cancelled,
    /// Only this job stopped after a task or consumer failed.
    Failed(Id, E),
}

/// Counts stay distinct from any application-level durable save checkpoint.
#[derive(Debug)]
pub struct JobReport<E> {
    /// Number handed to workers.
    pub dispatched: u64,
    /// Results accepted by the consumer.
    pub delivered: u64,
    /// Maximum admitted tasks at once, including results awaiting delivery.
    pub peak_in_flight: usize,
    /// Terminal job outcome.
    pub outcome: Outcome<E>,
}

/// Summary after all workers have been joined.
#[derive(Debug)]
pub struct Report<E> {
    /// One report per input stream in submission order.
    pub jobs: Vec<JobReport<E>>,
    /// High-water mark of bytes reserved across all jobs.
    pub peak_reserved: u64,
}

/// A single owner of the process CPU and transient task budgets.
#[derive(Debug)]
pub struct Pool {
    workers: usize,
    active_jobs: usize,
    bytes: u64,
}

impl Pool {
    /// Set CPU workers, active jobs and transient memory budget in bytes.
    /// Deduct shared immutable data and persistent worker scratch first.
    ///
    /// # Errors
    ///
    /// All three limits must be positive.
    pub fn new(workers: usize, active_jobs: usize, bytes: u64) -> Result<Self, Error> {
        if workers == 0 || active_jobs == 0 || bytes == 0 {
            return Err(Error::EmptyPool);
        }
        Ok(Self {
            workers,
            active_jobs,
            bytes,
        })
    }

    /// Run all streams with a shared set of scoped threads. Initialize scratch
    /// on the worker thread, which permits thread-local, non-`Send` state.
    /// The coordinator calls `consume` in completion order. It may block for
    /// backpressure. An operation or delivery error stops only the affected job.
    ///
    /// # Errors
    ///
    /// Returns a pool error if any task cannot fit, spawning fails or a
    /// worker stops unexpectedly. A failed run may already have delivered results.
    pub fn run<I, W, O, E>(
        &mut self,
        jobs: Vec<Job<I>>,
        init: impl Fn(usize) -> W + Sync,
        execute: impl Fn(&mut W, Task<I::Item>) -> Result<O, E> + Sync,
        consume: impl FnMut(Id, O) -> Result<(), E>,
    ) -> Result<Report<E>, Error>
    where
        I: Iterator,
        I::Item: Send,
        O: Send,
        E: Send,
    {
        for (job, stream) in jobs.iter().enumerate() {
            if stream.bytes > self.bytes {
                return Err(Error::Reservation {
                    job,
                    bytes: stream.bytes,
                    limit: self.bytes,
                });
            }
        }
        if jobs.is_empty() {
            return Ok(Report {
                jobs: Vec::new(),
                peak_reserved: 0,
            });
        }
        workers::run(self, jobs, &init, &execute, consume)
    }
}
