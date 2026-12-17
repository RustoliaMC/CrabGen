//! Coordinator-only state. Workers never take a lock to update job progress.

use super::{Error, Id, Job, JobReport, Outcome, Pool, Report, Task};
use std::collections::VecDeque;

struct Stream<I, E> {
    job: Job<I>,
    remaining: u8,
    pending: usize,
    ended: bool,
    report: JobReport<E>,
}

impl<I, E> Stream<I, E> {
    fn new(job: Job<I>) -> Self {
        Self {
            remaining: job.weight,
            job,
            pending: 0,
            ended: false,
            report: JobReport {
                dispatched: 0,
                delivered: 0,
                peak_in_flight: 0,
                outcome: Outcome::Completed,
            },
        }
    }

    fn stop_if_cancelled(&mut self) {
        if self.job.stop.cancelled() && matches!(self.report.outcome, Outcome::Completed) {
            self.report.outcome = Outcome::Cancelled;
            self.ended = true;
        }
    }

    fn finish<O>(
        &mut self,
        id: Id,
        result: Result<O, E>,
        consume: &mut impl FnMut(Id, O) -> Result<(), E>,
    ) {
        self.pending -= 1;
        self.stop_if_cancelled();
        if !matches!(self.report.outcome, Outcome::Completed) {
            return;
        }
        match result.and_then(|value| consume(id, value)) {
            Ok(()) => self.report.delivered += 1,
            Err(error) => {
                self.job.stop.cancel();
                self.report.outcome = Outcome::Failed(id, error);
                self.ended = true;
            }
        }
    }
}

pub(super) struct Queue<'a, I, E> {
    pool: &'a Pool,
    streams: Vec<Stream<I, E>>,
    active: VecDeque<usize>,
    next_job: usize,
    reserved: u64,
    peak: u64,
}

impl<'a, I: Iterator, E> Queue<'a, I, E> {
    pub(super) fn new(pool: &'a Pool, jobs: Vec<Job<I>>) -> Self {
        Self {
            pool,
            streams: jobs.into_iter().map(Stream::new).collect(),
            active: VecDeque::new(),
            next_job: 0,
            reserved: 0,
            peak: 0,
        }
    }

    fn admit(&mut self) {
        while self.active.len() < self.pool.active_jobs && self.next_job < self.streams.len() {
            self.active.push_back(self.next_job);
            self.next_job += 1;
        }
    }

    // Skip jobs at their CPU cap. When a turn needs more memory, let current
    // tasks drain so streams with smaller reservations cannot starve it.
    pub(super) fn next(&mut self) -> Result<Option<Task<I::Item>>, Error> {
        self.admit();
        let mut skipped = 0;
        while skipped < self.active.len() {
            let Some(&index) = self.active.front() else {
                break;
            };
            let stream = &mut self.streams[index];
            stream.stop_if_cancelled();
            if !stream.ended && stream.pending < stream.job.workers {
                if stream.job.bytes > self.pool.bytes - self.reserved {
                    return Ok(None);
                }
                if let Some(item) = stream.job.items.next() {
                    let id = Id {
                        job: index,
                        sequence: stream.report.dispatched,
                    };
                    stream.report.dispatched =
                        id.sequence.checked_add(1).ok_or(Error::Exhausted)?;
                    stream.pending += 1;
                    stream.report.peak_in_flight = stream.report.peak_in_flight.max(stream.pending);
                    self.reserved += stream.job.bytes;
                    self.peak = self.peak.max(self.reserved);
                    stream.remaining -= 1;
                    if stream.remaining == 0 {
                        stream.remaining = stream.job.weight;
                        self.active.rotate_left(1);
                    }
                    return Ok(Some(Task {
                        id,
                        item,
                        stop: stream.job.stop.clone(),
                    }));
                }
                stream.ended = true;
            }
            if stream.ended && stream.pending == 0 {
                self.active.pop_front();
                self.admit();
                // A newly admitted job has not yet been checked this round.
                skipped = 0;
            } else {
                self.active.rotate_left(1);
                skipped += 1;
            }
        }
        Ok(None)
    }

    pub(super) fn finish<O>(
        &mut self,
        id: Id,
        result: Result<O, E>,
        consume: &mut impl FnMut(Id, O) -> Result<(), E>,
    ) {
        let stream = &mut self.streams[id.job];
        stream.finish(id, result, consume);
        self.reserved -= stream.job.bytes;
    }

    pub(super) fn report(self) -> Report<E> {
        debug_assert_eq!(self.reserved, 0);
        debug_assert!(self.active.is_empty());
        Report {
            jobs: self.streams.into_iter().map(|job| job.report).collect(),
            peak_reserved: self.peak,
        }
    }
}
