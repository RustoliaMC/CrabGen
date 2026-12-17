//! Cooperative whole-world jobs with independent ordered CPU phases.
//!
//! A coordinator admits jobs before allocating their resident working sets.
//! Each active job executes on the same bounded set of workers. A worker
//! waiting for parallel tasks can run another job's work. No operation
//! under a storage permit may wait for work on this team.

use super::Error;
use rayon_core::{ThreadPool, ThreadPoolBuilder};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Condvar, Mutex, mpsc},
};

/// Scheduler limits for simultaneous jobs. Memory is in bytes. The caller
/// budgets every working set, including the job's parallel scratch space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Total CPU workers across the batch.
    pub workers: usize,
    /// Maximum simultaneously admitted worlds.
    pub active: usize,
    /// Maximum sum of resident job reservations.
    pub bytes: u64,
    /// Maximum concurrent storage sections.
    pub writers: usize,
}

/// A job to admit in submission order. Use a positive reservation and cap.
#[derive(Debug)]
pub struct Work<I> {
    /// Job-specific inputs.
    pub input: I,
    /// Bytes reserved from admission through completion.
    pub bytes: u64,
    /// Additional worker limit for this job's parallel phases.
    pub workers: usize,
}

/// Shared worker set for jobs with sequential and parallel phases.
#[derive(Debug)]
pub struct Team {
    pool: ThreadPool,
    limits: Limits,
    storage: Storage,
}

/// Context for one admitted job. The worker and storage budgets are
/// shared with every other job in the same run.
#[derive(Debug)]
pub struct Lane<'a> {
    team: &'a Team,
    workers: usize,
}

enum Event<P, R> {
    Progress(usize, P),
    Done(usize, u64, Result<R, Error>),
}

impl Team {
    /// Start one fixed worker set.
    ///
    /// # Errors
    /// Fails for zero limits or a worker creation error.
    pub fn new(limits: Limits) -> Result<Self, Error> {
        if limits.workers == 0 || limits.bytes == 0 || limits.active == 0 || limits.writers == 0 {
            return Err(Error::EmptyPool);
        }
        let pool = ThreadPoolBuilder::new()
            .num_threads(limits.workers)
            .thread_name(|i| format!("crabgen-{i}"))
            .stack_size(4 << 20)
            .build()
            .map_err(|source| Error::TeamLaunch(Box::new(source)))?;
        Ok(Self {
            pool,
            storage: Storage::new(limits.writers),
            limits,
        })
    }

    /// Run independent jobs. Reserve entire declared working sets before
    /// dispatch and bound pending progress messages. The caller receives
    /// progress on its own thread and final outcomes in submission order.
    /// An operation may return its own error as part of the output.
    ///
    /// # Errors
    /// Rejects invalid or unserviceable jobs before dispatching any work.
    /// A panicking job becomes an individual worker failure.
    pub fn run<I: Send, P: Send, R: Send>(
        &mut self,
        jobs: Vec<Work<I>>,
        execute: impl Fn(usize, &Lane<'_>, I, &mut dyn FnMut(P)) -> R + Sync,
        mut notify: impl FnMut(usize, P),
    ) -> Result<Vec<Result<R, Error>>, Error> {
        for (job, work) in jobs.iter().enumerate() {
            if work.bytes == 0 || work.workers == 0 {
                return Err(Error::InvalidJob);
            }
            if work.bytes > self.limits.bytes {
                return Err(Error::Reservation {
                    job,
                    bytes: work.bytes,
                    limit: self.limits.bytes,
                });
            }
        }
        let mut results: Vec<_> = (0..jobs.len()).map(|_| None).collect();
        let mut pending = jobs.into_iter().enumerate().peekable();
        let active_limit = self.limits.active.min(self.limits.workers);
        let mut active = 0;
        let mut free = self.limits.bytes;
        let (send, events) = mpsc::sync_channel(self.limits.workers);
        let team = &*self;
        let run = &execute;
        self.pool.in_place_scope_fifo(|scope| {
            // Drop the receiver before joining the scope on any early exit.
            let events = events;
            loop {
                while active < active_limit
                    && pending.peek().is_some_and(|(_, job)| job.bytes <= free)
                {
                    let Some((index, job)) = pending.next() else {
                        break;
                    };
                    active += 1;
                    free -= job.bytes;
                    let channel = send.clone();
                    scope.spawn_fifo(move |_| {
                        let lane = Lane {
                            team,
                            workers: job.workers.min(team.limits.workers),
                        };
                        let result = catch_unwind(AssertUnwindSafe(|| {
                            run(index, &lane, job.input, &mut |value| {
                                let _ = channel.send(Event::Progress(index, value));
                            })
                        }))
                        .map_err(|_| Error::WorkerStopped);
                        let _ = channel.send(Event::Done(index, job.bytes, result));
                    });
                }
                if active == 0 {
                    break;
                }
                match events.recv().map_err(|_| Error::WorkerStopped)? {
                    Event::Progress(index, value) => notify(index, value),
                    Event::Done(index, bytes, result) => {
                        active -= 1;
                        free += bytes;
                        results[index] = Some(result);
                    }
                }
            }
            Ok::<_, Error>(())
        })?;
        results
            .into_iter()
            .map(|item| item.ok_or(Error::WorkerStopped))
            .collect()
    }
}

impl Lane<'_> {
    /// The job's CPU cap after applying process limits.
    #[must_use]
    pub const fn workers(&self) -> usize {
        self.workers
    }

    /// Map a bounded group of independent inputs, restoring submission
    /// order before returning. Scratch never leaves its creating worker.
    /// Include inputs and retained results in the job reservation. A
    /// failure stops the current phase after in-flight operations drain.
    ///
    /// # Errors
    /// Returns the error from a failing operation.
    pub fn ordered<I: Send, W, T: Send, E: Send>(
        &self,
        items: Vec<I>,
        init: impl Fn(usize) -> W + Sync,
        execute: impl Fn(&mut W, I) -> Result<T, E> + Sync,
    ) -> Result<Vec<T>, E> {
        let count = items.len();
        if count == 0 {
            return Ok(Vec::new());
        }
        let workers = self.workers.min(count);
        let queue = Mutex::new(items.into_iter().enumerate());
        let stop = super::Cancellation::default();
        let mut outputs: Vec<_> = (0..workers).map(|_| Vec::new()).collect();
        self.team.pool.scope_fifo(|scope| {
            for (slot, buffer) in outputs.iter_mut().enumerate() {
                let (init, execute, queue, stop) = (&init, &execute, &queue, &stop);
                scope.spawn_fifo(move |_| {
                    let mut scratch = init(slot);
                    while !stop.cancelled() {
                        let next = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .next();
                        let Some((index, input)) = next else {
                            break;
                        };
                        let value = execute(&mut scratch, input);
                        if value.is_err() {
                            stop.cancel();
                        }
                        buffer.push((index, value));
                    }
                });
            }
        });
        let mut merged: Vec<_> = outputs.into_iter().flatten().collect();
        merged.sort_unstable_by_key(|(index, _)| *index);
        merged.into_iter().map(|(_, value)| value).collect()
    }

    /// Enter a bounded storage section. The callback must not schedule
    /// additional parallel work or recursively take a storage permit.
    pub fn write<T>(&self, action: impl FnOnce() -> T) -> T {
        let _permit = self.team.storage.take();
        action()
    }
}

#[derive(Debug)]
struct Storage {
    available: Mutex<usize>,
    changed: Condvar,
}
impl Storage {
    fn new(count: usize) -> Self {
        Self {
            available: Mutex::new(count),
            changed: Condvar::new(),
        }
    }
    fn take(&self) -> Permit<'_> {
        let count = self
            .available
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut free = self
            .changed
            .wait_while(count, |n| *n == 0)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *free -= 1;
        Permit(self)
    }
}
struct Permit<'a>(&'a Storage);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut free = self
            .0
            .available
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *free += 1;
        self.0.changed.notify_one();
    }
}
