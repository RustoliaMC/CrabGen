//! One coordinator, one inbox per thread and one shared completion channel.

use super::{Error, Id, Job, Pool, Report, Task, dispatch::Queue};
use std::{
    sync::mpsc::{self, Receiver, Sender, SyncSender},
    thread,
};

enum Event<O, E> {
    Finished(usize, Id, Result<O, E>),
    Stopped,
}

// Send a terminal event even when a worker unwinds. The coordinator can
// then drop every inbox and join all remaining workers without blocking.
struct Exit<O, E>(Sender<Event<O, E>>);

impl<O, E> Drop for Exit<O, E> {
    fn drop(&mut self) {
        let _ = self.0.send(Event::Stopped);
    }
}

pub(super) fn run<I, W, O, E>(
    pool: &Pool,
    jobs: Vec<Job<I>>,
    init: &(impl Fn(usize) -> W + Sync),
    execute: &(impl Fn(&mut W, Task<I::Item>) -> Result<O, E> + Sync),
    consume: impl FnMut(Id, O) -> Result<(), E>,
) -> Result<Report<E>, Error>
where
    I: Iterator,
    I::Item: Send,
    O: Send,
    E: Send,
{
    thread::scope(|scope| {
        // There is only one dispatched task per worker. This bounds normal
        // completions by the worker count without blocking an exit notifier.
        let (events, finished) = mpsc::channel();
        let mut workers = Vec::new();
        let mut senders = Vec::new();
        let mut launch = Ok(());
        for worker in 0..pool.workers {
            let (sender, receiver) = mpsc::sync_channel::<Task<I::Item>>(1);
            let events = events.clone();
            let builder = thread::Builder::new().name(format!("crabgen-{worker}"));
            match builder.spawn_scoped(scope, move || {
                let exit = Exit(events);
                let mut state = init(worker);
                while let Ok(task) = receiver.recv() {
                    let id = task.id;
                    let result = execute(&mut state, task);
                    if exit.0.send(Event::Finished(worker, id, result)).is_err() {
                        break;
                    }
                }
            }) {
                Ok(handle) => {
                    senders.push(sender);
                    workers.push(handle);
                }
                Err(source) => {
                    launch = Err(Error::Launch { worker, source });
                    break;
                }
            }
        }
        drop(events);
        let mut outcome =
            launch.and_then(|()| coordinate(Queue::new(pool, jobs), &senders, &finished, consume));
        drop(senders);
        for worker in workers {
            if worker.join().is_err() {
                outcome = Err(Error::WorkerStopped);
            }
        }
        outcome
    })
}

fn coordinate<I: Iterator, O, E>(
    mut queue: Queue<'_, I, E>,
    senders: &[SyncSender<Task<I::Item>>],
    finished: &Receiver<Event<O, E>>,
    mut consume: impl FnMut(Id, O) -> Result<(), E>,
) -> Result<Report<E>, Error> {
    let mut idle: Vec<_> = (0..senders.len()).rev().collect();
    loop {
        while let Some(&worker) = idle.last() {
            let Some(task) = queue.next()? else {
                break;
            };
            senders[worker]
                .send(task)
                .map_err(|_| Error::WorkerStopped)?;
            idle.pop();
        }
        if idle.len() == senders.len() {
            return Ok(queue.report());
        }
        match finished.recv() {
            Ok(Event::Finished(worker, id, result)) => {
                queue.finish(id, result, &mut consume);
                idle.push(worker);
            }
            Ok(Event::Stopped) | Err(_) => return Err(Error::WorkerStopped),
        }
    }
}
