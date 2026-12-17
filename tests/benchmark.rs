//! CLI validation and opt-in terrain replay through the shared request.
use crabgen::{
    ChunkPlan,
    benchmark::{self, Cancellation, Error, Request},
};
use std::{num::NonZeroUsize, path::PathBuf, process::Command};

fn request() -> Request {
    Request {
        data: PathBuf::from("absent-cache"),
        threads: NonZeroUsize::MIN,
        seeds: vec![0],
        plan: ChunkPlan::square(16, -1, 8).unwrap(),
    }
}

#[test]
fn rejects_bad_workloads_before_loading_data() {
    let mut req = request();
    let stop = Cancellation::default();
    stop.cancel();
    assert!(matches!(
        req.run(&stop, |_| unreachable!()),
        Err(Error::Cancelled)
    ));
    req.seeds.clear();
    assert!(matches!(
        req.run(&Cancellation::default(), |_| unreachable!()),
        Err(Error::Workload)
    ));
}

#[test]
fn validation_and_exit_codes() {
    let cache = tempfile::tempdir().unwrap();
    for (args, status) in [
        (&["32"][..], 2),
        (&["0", "--seed", "1"], 2),
        (&["1", "2", "--seed", "1"], 2),
        (&["1", "--threads", "0", "--seed", "1"], 2),
        (&["1", "--seed", "0", "--random-seed"], 2),
        (&["1", "--random-seed"], 1),
        (&["1", "--seed", "-9223372036854775808", "--seed", "🦀"], 1),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
            .arg("benchmark")
            .args(args)
            .arg("--data")
            .arg(cache.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{args:?} {output:?}");
        assert_eq!(output.stdout, b"");
        assert_ne!(output.stderr, b"");
        if args.contains(&"🦀") {
            assert!(
                String::from_utf8(output.stderr)
                    .unwrap()
                    .contains("Seeds [-9223372036854775808, 1772802]")
            );
        }
    }
    assert_eq!(cache.path().read_dir().unwrap().count(), 0);
}

#[test]
#[ignore = "requires the verified local 26.4 CRABGEN_DATA cache with reports"]
fn concurrent_and_serial_workloads_match() {
    let mut req = Request {
        data: std::env::var_os("CRABGEN_DATA").unwrap().into(),
        seeds: vec![i64::MIN, 0, i64::MAX, 12345, i64::MIN],
        ..request()
    };
    let stop = Cancellation::default();
    let mut next = 1;
    let expected = req
        .run(&stop, |p| {
            assert_eq!(p.completed, next);
            assert_eq!(p.total, 10);
            assert!(p.rate().is_finite());
            next += 1;
        })
        .unwrap();
    assert_eq!(next, 11);
    assert_eq!(expected.threads, 1);
    assert_eq!(expected.checksums[0], expected.checksums[4]);
    assert_ne!(expected.checksums[0], expected.checksums[2]);
    req.threads = NonZeroUsize::new(3).unwrap();
    let actual = req.run(&stop, |_| {}).unwrap();
    assert_eq!(actual.checksums, expected.checksums);
    assert_eq!(
        actual.threads,
        req.threads.min(benchmark::available_threads()).get()
    );
    req.seeds.truncate(1);
    req.plan = ChunkPlan::square(512, 0, 0).unwrap();
    let result = req.run(&stop, |_| stop.cancel());
    assert!(matches!(result, Err(Error::Cancelled)));
}
