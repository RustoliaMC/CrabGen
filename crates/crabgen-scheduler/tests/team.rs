//! Whole-world and per-phase limits, including cross-job backpressure.
use crabgen_scheduler::{
    Error,
    team::{Limits, Team, Work},
};
use std::{
    collections::HashSet,
    sync::{
        Barrier, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

fn limits() -> Limits {
    Limits {
        workers: 3,
        active: 2,
        bytes: 64,
        writers: 1,
    }
}
fn job(input: usize, bytes: u64) -> Work<usize> {
    Work {
        input,
        bytes,
        workers: 3,
    }
}

#[test]
fn concurrent_worlds_share_workers_and_restore_order() {
    let mut team = Team::new(limits()).unwrap();
    let barrier = Barrier::new(2);
    let seen = Mutex::new(HashSet::new());
    let caller = thread::current().id();
    let mut progress = Vec::new();
    let writing = AtomicUsize::new(0);
    let results = team
        .run(
            vec![job(10, 32), job(20, 32), job(30, 64)],
            |index, lane, start, event| {
                seen.lock().unwrap().insert(thread::current().id());
                event(start);
                if index < 2 {
                    barrier.wait();
                }
                let values = lane
                    .ordered(
                        (0..90).rev().collect(),
                        |_| std::rc::Rc::new(()),
                        |_, i| {
                            seen.lock().unwrap().insert(thread::current().id());
                            Ok::<_, ()>(start + i)
                        },
                    )
                    .unwrap();
                lane.write(|| {
                    assert_eq!(writing.fetch_add(1, Ordering::SeqCst), 0);
                    assert_eq!(writing.fetch_sub(1, Ordering::SeqCst), 1);
                });
                event(values[0]);
                values
            },
            |index, p| {
                assert_eq!(caller, thread::current().id());
                progress.push((index, p));
            },
        )
        .unwrap();
    let ids = seen.into_inner().unwrap();
    assert!((2..=3).contains(&ids.len()));
    assert!(!ids.contains(&caller));
    assert_eq!(progress.len(), 6);
    assert_eq!(progress[4..], [(2, 30), (2, 119)]);
    for (i, result) in results.into_iter().enumerate() {
        let start = 10 * (i + 1);
        assert_eq!(
            result.unwrap(),
            (start..start + 90).rev().collect::<Vec<_>>()
        );
    }
}

#[test]
fn one_worker_drains_failures_before_admitting_more_work() {
    let mut team = Team::new(Limits {
        workers: 1,
        ..limits()
    })
    .unwrap();
    let results = team
        .run(
            vec![job(1, 1), job(2, 2)],
            |_, lane, n, _| {
                assert_eq!(lane.workers(), 1);
                lane.ordered(
                    vec![n, 2, 3],
                    |_| (),
                    |(), x| if x == 1 { Err(x) } else { Ok(x) },
                )
            },
            |_, (): ()| (),
        )
        .unwrap();
    assert_eq!(results[0].as_ref().unwrap(), &Err(1));
    assert_eq!(results[1].as_ref().unwrap(), &Ok(vec![2, 2, 3]));
}

#[test]
fn a_panicking_writer_returns_the_permit() {
    let mut team = Team::new(Limits {
        active: 1,
        ..limits()
    })
    .unwrap();
    let results = team
        .run(
            vec![job(1, 1), job(2, 1)],
            |index, lane, n, _| {
                lane.write(|| {
                    assert_ne!(index, 0);
                    n
                })
            },
            |_, (): ()| (),
        )
        .unwrap();
    assert!(matches!(results[0], Err(Error::WorkerStopped)));
    assert_eq!(results[1].as_ref().unwrap(), &2);
}

#[test]
fn validate_all_jobs_before_starting_any() {
    let mut team = Team::new(limits()).unwrap();
    let results = team.run(
        vec![job(0, 1), job(1, 65)],
        |_, _, _, _| panic!(),
        |_, (): ()| (),
    );
    assert!(matches!(results, Err(Error::Reservation { job: 1, .. })));
}
