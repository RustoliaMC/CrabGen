//! Public API checks for fairness, overlap, cancellation and failure isolation.
#![cfg(test)]
use crabgen_scheduler::{Error, Job, Outcome, Pool};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    },
};

#[test]
fn worker_state_can_be_thread_local_and_one_job_overlaps() {
    let mut pool = Pool::new(4, 1, 40).unwrap();
    let gate = Barrier::new(4);
    let mut workers = Vec::new();
    let report = pool
        .run(
            vec![Job::new(0..4, 10).unwrap()],
            |i| Rc::new(Cell::new(i)),
            |state, _| {
                gate.wait();
                Ok::<_, ()>(state.get())
            },
            |_, worker| {
                workers.push(worker);
                Ok(())
            },
        )
        .unwrap();
    workers.sort_unstable();
    assert_eq!(workers, [0, 1, 2, 3]);
    assert_eq!(report.jobs[0].delivered, 4);
    assert_eq!(report.peak_reserved, 40);
}

#[test]
fn jobs_progress_concurrently_with_independent_caps() {
    let mut pool = Pool::new(3, 2, 10).unwrap();
    let gate = Barrier::new(3);
    let jobs = vec![
        Job::new(0..2, 4).unwrap().with_limits(2, 2).unwrap(),
        Job::new(0..1, 2).unwrap().with_limits(1, 1).unwrap(),
        Job::new(0..4, 5).unwrap(),
    ];
    let report = pool
        .run(
            jobs,
            |_| (),
            |(), task| {
                if task.id.job < 2 {
                    gate.wait();
                }
                Ok::<_, ()>(())
            },
            |_, ()| Ok(()),
        )
        .unwrap();
    assert_eq!(report.peak_reserved, 10);
    assert_eq!(report.jobs[0].peak_in_flight, 2);
    assert_eq!(report.jobs[1].peak_in_flight, 1);
    assert!(report.jobs[2].peak_in_flight <= 2);
    assert_eq!(report.jobs[2].delivered, 4);
}

#[test]
fn weighted_turns_do_not_change_sequence_ids() {
    let jobs = vec![
        Job::new(0..6, 1).unwrap().with_limits(1, 2).unwrap(),
        Job::new(0..3, 1).unwrap(),
    ];
    let mut order = Vec::new();
    Pool::new(1, 2, 1)
        .unwrap()
        .run(
            jobs,
            |_| (),
            |(), task| Ok::<_, ()>(task.item),
            |id, index: u64| {
                assert_eq!(index, id.sequence);
                order.push(id.job);
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(order, [0, 0, 1, 0, 0, 1, 0, 0, 1]);
}

#[test]
fn cancellation_and_task_and_delivery_failures_are_local() {
    let jobs: Vec<_> = (0..5).map(|_| Job::new(0..6, 1).unwrap()).collect();
    let stop = jobs[1].cancellation();
    jobs[2].cancellation().cancel();
    let report = Pool::new(1, 5, 1)
        .unwrap()
        .run(
            jobs,
            |_| (),
            |(), task| {
                if task.id.job == 0 && task.item == 1 {
                    return Err("generation");
                }
                Ok(task.item)
            },
            |id, value| {
                if id.job == 1 && value == 0 {
                    stop.cancel();
                }
                if id.job == 3 {
                    return Err("write");
                }
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(
        report.jobs[0].outcome,
        Outcome::Failed(_, "generation")
    ));
    assert_eq!(report.jobs[0].delivered, 1);
    assert_eq!(report.jobs[1].outcome, Outcome::Cancelled);
    assert_eq!(report.jobs[1].dispatched, 1);
    assert_eq!(report.jobs[2].outcome, Outcome::Cancelled);
    assert_eq!(report.jobs[2].dispatched, 0);
    assert!(matches!(
        report.jobs[3].outcome,
        Outcome::Failed(_, "write")
    ));
    assert_eq!(report.jobs[3].delivered, 0);
    assert_eq!(report.jobs[4].outcome, Outcome::Completed);
    assert_eq!(report.jobs[4].delivered, 6);
}

#[test]
fn stops_admission_and_suppresses_in_flight_results() {
    let job = Job::new(0..1_000_000, 1).unwrap();
    let gate = Barrier::new(2);
    let report = Pool::new(2, 1, 2)
        .unwrap()
        .run(
            vec![job],
            |_| (),
            |(), task| {
                gate.wait();
                task.stop.cancel();
                Ok::<_, ()>(task.item)
            },
            |_, _| panic!("cancelled result delivered"),
        )
        .unwrap();
    assert_eq!(report.jobs[0].delivered, 0);
    assert_eq!(report.jobs[0].outcome, Outcome::Cancelled);
}

#[test]
fn rejects_excessive_cost_before_launch_or_reading_inputs() {
    let mut pool = Pool::new(1, 1, 64).unwrap();
    let count = AtomicUsize::new(0);
    let jobs = vec![
        Job::new(
            (0..10).inspect(|_| {
                count.fetch_add(1, Ordering::Relaxed);
            }),
            65,
        )
        .unwrap(),
    ];
    let run = pool.run(jobs, |_| (), |(), _| Ok::<_, ()>(()), |_, ()| Ok(()));
    assert!(matches!(run, Err(Error::Reservation { job: 0, .. })));
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert!(Pool::new(0, 1, 1).is_err());
    assert!(Pool::new(1, 0, 1).is_err());
    assert!(Pool::new(1, 1, 0).is_err());
    assert!(Job::new(0..1, 0).is_err());
    assert!(Job::new(0..1, 1).unwrap().with_limits(1, 0).is_err());
}

#[test]
fn unexpected_worker_exit_never_strands_the_coordinator() {
    let mut pool = Pool::new(2, 1, 2).unwrap();
    let result = pool.run(
        vec![Job::new(0..5, 1).unwrap()],
        |_| (),
        |(), task| {
            assert_ne!(task.item, 0, "injected fault");
            Ok::<_, ()>(())
        },
        |_, ()| Ok(()),
    );
    assert!(matches!(result, Err(Error::WorkerStopped)));
}

#[test]
fn queued_cancellation_and_empty_stream_do_not_block_the_next_job() {
    let jobs = vec![
        Job::new(0..5, 1).unwrap(),
        Job::new(0..0, 1).unwrap(),
        Job::new(0..2, 1).unwrap(),
    ];
    jobs[0].cancellation().cancel();
    let report = Pool::new(2, 1, 2)
        .unwrap()
        .run(
            jobs,
            |_| (),
            |(), task| Ok::<_, ()>(task.item),
            |_, _| Ok(()),
        )
        .unwrap();
    assert_eq!(report.jobs[0].outcome, Outcome::Cancelled);
    assert_eq!(report.jobs[1].outcome, Outcome::Completed);
    assert_eq!(report.jobs[1].delivered, 0);
    assert_eq!(report.jobs[2].delivered, 2);
}

#[test]
fn admission_stays_bounded_until_the_consumer_returns() {
    let requested = Cell::new(0);
    let items = (0..50).inspect(|_| requested.set(requested.get() + 1));
    let mut accepted = 0;
    let report = Pool::new(4, 1, 9)
        .unwrap()
        .run(
            vec![Job::new(items, 4).unwrap()],
            |_| (),
            |(), task| Ok::<_, ()>(task.item),
            |_, _| {
                assert!(requested.get() - accepted <= 2);
                accepted += 1;
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(report.peak_reserved, 8);
    assert_eq!(accepted, 50);
}
