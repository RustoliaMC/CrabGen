//! One coordinator per active desktop action. Coalesce progress at the producer.

use crabgen_app::action::{Cancellation, Error, Progress, Report, Request};
use crabgen_app::create::batch::State;
use std::{
    io,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Debug)]
pub(super) struct Worker {
    stop: Cancellation,
    latest: Arc<Mutex<Option<Progress>>>,
    worlds: Vec<Cancellation>,
    progress: Arc<Mutex<Vec<Option<State>>>>,
    thread: Option<JoinHandle<Result<Report, Error>>>,
}

#[derive(Debug)]
pub(super) enum Outcome {
    Finished(Report),
    Cancelled,
    Failed(String),
}

impl Worker {
    pub(super) fn launch(request: Request) -> io::Result<Self> {
        let stop = Cancellation::default();
        let latest = Arc::new(Mutex::new(None));
        let flag = stop.clone();
        let shared = Arc::clone(&latest);
        let len = match &request {
            Request::Batch(b) => b.worlds.len(),
            _ => 0,
        };
        let worlds: Vec<_> = (0..len).map(|_| Cancellation::default()).collect();
        let signals = worlds.clone();
        let progress = Arc::new(Mutex::new(vec![None; len]));
        let states = Arc::clone(&progress);
        let thread = thread::Builder::new()
            .name("crabgen-coordinator".into())
            .spawn(move || {
                if let Request::Batch(batch) = request {
                    return batch
                        .run(&signals, |i, state| {
                            if let Ok(mut values) = states.lock() {
                                values[i] = Some(state);
                            }
                        })
                        .map(Report::Batch)
                        .map_err(Error::from);
                }
                request.run(&flag, |event| {
                    if let Ok(mut state) = shared.lock() {
                        *state = Some(event);
                    }
                })
            })?;
        Ok(Self {
            stop,
            latest,
            worlds,
            progress,
            thread: Some(thread),
        })
    }

    pub(super) fn cancel(&self) {
        self.stop.cancel();
        for signal in &self.worlds {
            signal.cancel();
        }
    }

    pub(super) fn cancel_world(&self, index: usize) {
        if let Some(signal) = self.worlds.get(index) {
            signal.cancel();
        }
    }

    pub(super) fn stopping_world(&self, index: usize) -> bool {
        self.worlds.get(index).is_some_and(Cancellation::cancelled)
    }

    pub(super) fn states(&self) -> Vec<Option<State>> {
        self.progress
            .lock()
            .map_or_else(|_| Vec::new(), |s| s.clone())
    }

    pub(super) fn stopping(&self) -> bool {
        self.stop.cancelled()
    }

    pub(super) fn latest(&self) -> Option<Progress> {
        self.latest.lock().ok().and_then(|p| *p)
    }

    pub(super) fn poll(&mut self) -> Option<Outcome> {
        if !self.thread.as_ref()?.is_finished() {
            return None;
        }
        Some(match self.thread.take()?.join() {
            Ok(Ok(report)) => Outcome::Finished(report),
            Ok(Err(Error::Cancelled)) => Outcome::Cancelled,
            Ok(Err(error)) => Outcome::Failed(error.to_string()),
            Err(_) => Outcome::Failed("The background task stopped unexpectedly.".into()),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.cancel();
            // The coordinator never waits for the UI, including during shutdown.
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinator_completes_without_an_event_loop() {
        let mut work = Worker::launch(Request::Versions).unwrap();
        while !work.thread.as_ref().unwrap().is_finished() {
            thread::yield_now();
        }
        assert!(matches!(
            work.poll(),
            Some(Outcome::Finished(Report::Versions))
        ));
        assert!(work.poll().is_none());
    }
}
