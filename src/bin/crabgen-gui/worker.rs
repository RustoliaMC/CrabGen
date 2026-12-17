//! One coordinator per active desktop action. Coalesce progress at the producer.

use crabgen::action::{Cancellation, Error, Progress, Report, Request};
use std::{
    io,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Debug)]
pub(super) struct Worker {
    stop: Cancellation,
    latest: Arc<Mutex<Option<Progress>>>,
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
        let thread = thread::Builder::new()
            .name("crabgen-coordinator".into())
            .spawn(move || {
                request.run(&flag, |event| {
                    if let Ok(mut state) = shared.lock() {
                        *state = Some(event);
                    }
                })
            })?;
        Ok(Self {
            stop,
            latest,
            thread: Some(thread),
        })
    }

    pub(super) fn cancel(&self) {
        self.stop.cancel();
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
