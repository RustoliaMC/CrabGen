//! A host schedules disjoint Java 26.3 feature windows over its own mutable columns.
#![cfg(test)]
#![cfg(feature = "java-26-3")]

use crabgen_engine::{
    ChunkPos,
    feature_263::{FeaturePlan, PlanError, RunError},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Barrier,
    thread,
};

// Straddle both a negative region boundary and the Z axis origin.
const ORIGIN: ChunkPos = ChunkPos(-32, 0);
const SPRING: ChunkPos = ChunkPos(-35, -3);

fn square(ChunkPos(x, z): ChunkPos, radius: i32) -> Vec<ChunkPos> {
    (-radius..=radius)
        .flat_map(|dz| (-radius..=radius).map(move |dx| ChunkPos(x + dx, z + dz)))
        .collect()
}

fn covers(ChunkPos(x, z): ChunkPos, other: ChunkPos, radius: u32) -> bool {
    x.abs_diff(other.0).max(z.abs_diff(other.1)) <= radius
}

#[derive(Debug, PartialEq, Eq)]
struct Column {
    at: ChunkPos,
    visits: Vec<ChunkPos>,
    wet: bool,
}

impl Column {
    fn new(at: ChunkPos) -> Self {
        Self {
            at,
            visits: Vec::new(),
            wet: at == SPRING,
        }
    }
}

// A spring can spread across touching corners only if the next source
// reads the previous writes before it fills its own nine columns.
fn spread(source: ChunkPos, columns: [&mut Column; 9]) {
    let wet = columns.iter().any(|column| column.wet);
    for (column, expected) in columns.into_iter().zip(square(source, 1)) {
        assert_eq!(column.at, expected);
        column.visits.push(source);
        column.wet = wet;
    }
}

fn replay(plan: &FeaturePlan, sources: &[ChunkPos]) -> (HashMap<ChunkPos, Column>, bool) {
    let mut loaded = HashSet::new();
    let mut visited = HashSet::new();
    let mut concurrent = false;
    let result = plan
        .execute(
            |at| {
                assert!(loaded.insert(at), "loaded twice at {at:?}");
                Ok::<_, ()>(Column::new(at))
            },
            |batch| {
                let mut footprint = HashSet::new();
                for window in &*batch {
                    let source = window.source();
                    assert!(visited.insert(source));
                    for pos in square(source, 1) {
                        assert!(footprint.insert(pos), "shared batch column {pos:?}");
                    }
                }

                // No dependency on worker speed or on which disjoint sources
                // the plan groups. Admit at most two workers at a time.
                for pair in batch.chunks_mut(2) {
                    let (first, rest) = pair.split_first_mut().unwrap();
                    let Some(second) = rest.first_mut() else {
                        spread(first.source(), first.columns());
                        continue;
                    };
                    concurrent = true;
                    let gate = Barrier::new(2);
                    thread::scope(|scope| {
                        scope.spawn(|| {
                            gate.wait();
                            spread(first.source(), first.columns());
                        });
                        gate.wait();
                        spread(second.source(), second.columns());
                    });
                }
                Ok(())
            },
        )
        .unwrap();
    let mut expected = HashSet::new();
    let first_use = sources
        .iter()
        .flat_map(|&at| square(at, 1))
        .filter(|&at| expected.insert(at));
    assert!(first_use.eq(plan.inputs().iter().copied()));
    assert_eq!(loaded, expected);
    assert_eq!(visited, sources.iter().copied().collect::<HashSet<_>>());
    assert!(result.iter().map(|(at, _)| at).eq(plan.inputs()));
    let mut output = HashMap::new();
    for (at, column) in result {
        assert_eq!(column.at, at);
        let serial: Vec<_> = sources
            .iter()
            .copied()
            .filter(|&s| covers(s, at, 1))
            .collect();
        assert_eq!(column.visits, serial, "wrong source order at {at:?}");
        assert!(output.insert(at, column).is_none());
    }
    assert_eq!(output.keys().copied().collect::<HashSet<_>>(), expected);
    (output, concurrent)
}

#[test]
fn complete_targets_exclude_the_unfinished_border_and_any_holes() {
    for radius in [3, 2, 1] {
        let sources = square(ORIGIN, radius);
        let plan = FeaturePlan::new(&sources).unwrap();
        let inputs = square(ORIGIN, radius + 1);
        let complete = square(ORIGIN, radius - 1);
        for at in &inputs {
            assert_eq!(plan.check_target(*at).is_ok(), complete.contains(at));
        }
        let (output, _) = replay(&plan, &sources);
        assert_eq!(output.len(), inputs.len());
        for target in complete {
            assert_eq!(output[&target].visits.len(), 9);
        }
    }
    let mut sources = square(ORIGIN, 2);
    let missing = ChunkPos(-33, 1);
    sources.retain(|&at| at != missing);
    let plan = FeaturePlan::new(&sources).unwrap();
    assert!(plan.inputs().contains(&missing));
    assert_eq!(
        plan.check_target(ORIGIN),
        Err(PlanError::Incomplete {
            target: ORIGIN,
            writer: missing
        })
    );
    assert!(plan.check_target(ChunkPos(-31, -1)).is_ok());
}

#[test]
fn parallel_windows_preserve_diagonal_read_after_write_in_both_orders() {
    let mut sources = [ChunkPos(-34, -2), ORIGIN, ChunkPos(-30, 2), ChunkPos(0, 0)];
    let end = ChunkPos(-29, 3);
    let forward = FeaturePlan::new(&sources).unwrap();
    let (downstream, parallel) = replay(&forward, &sources);
    assert!(parallel, "independent source never shared a batch");
    assert!(downstream[&end].wet);
    assert!(!downstream[&ChunkPos(0, 0)].wet);
    sources.reverse();
    let reverse = FeaturePlan::new(&sources).unwrap();
    let (upstream, _) = replay(&reverse, &sources);
    assert!(!upstream[&end].wet);
    assert!(upstream[&SPRING].wet);
}

#[test]
fn failed_load_and_cancelled_writes_leave_the_same_plan_reusable() {
    let sources = [ORIGIN, ChunkPos(-31, -1)];
    let plan = FeaturePlan::new(&sources).unwrap();
    let mut started = false;
    let failed = plan.execute(
        |at| {
            if at == ORIGIN {
                Err("missing")
            } else {
                Ok(Column::new(at))
            }
        },
        |_| {
            started = true;
            Ok(())
        },
    );
    assert!(matches!(
        failed,
        Err(RunError::Load {
            position: ORIGIN,
            source: "missing"
        })
    ));
    assert!(!started);

    let mut applied = Vec::new();
    let cancelled = plan.execute(
        |at| Ok(Column::new(at)),
        |batch| {
            for window in batch {
                applied.push(window.source());
                spread(window.source(), window.columns());
            }
            Err("cancelled")
        },
    );
    assert!(matches!(cancelled, Err(RunError::Placement("cancelled"))));
    assert_eq!(applied, [ORIGIN]);
    let (retried, _) = replay(&plan, &sources);
    assert_eq!(retried[&ORIGIN].visits, sources);
}

#[test]
fn admission_checks_duplicates_and_world_limits_before_offsets() {
    assert!(matches!(FeaturePlan::new(&[]), Err(PlanError::Empty)));
    assert!(matches!(
        FeaturePlan::new(&[ORIGIN, SPRING, ORIGIN]),
        Err(PlanError::Duplicate(ORIGIN))
    ));
    let corners = [
        ChunkPos(-1_874_990, 1_874_989),
        ChunkPos(1_874_989, -1_874_990),
    ];
    let plan = FeaturePlan::new(&corners).unwrap();
    assert_eq!(plan.inputs().len(), 18);
    assert!(plan.inputs().iter().all(|p| p.biome_window().is_ok()));
    for at in corners {
        assert_eq!(plan.check_target(at), Err(PlanError::Bounds(at)));
    }
    for edge in [
        i32::MIN,
        -1_874_992,
        -1_874_991,
        1_874_990,
        1_874_991,
        i32::MAX,
    ] {
        for at in [ChunkPos(edge, 0), ChunkPos(0, edge)] {
            assert!(
                matches!(FeaturePlan::new(&[ORIGIN, at]), Err(PlanError::Bounds(pos)) if pos == at)
            );
            assert_eq!(plan.check_target(at), Err(PlanError::Bounds(at)));
        }
    }
}

#[test]
fn a_512_block_square_runs_each_source_once_with_a_partial_border() {
    let sources: Vec<_> = (-17..17)
        .flat_map(|z| (-17..17).map(move |x| ChunkPos(x, z)))
        .collect();
    let plan = FeaturePlan::new(&sources).unwrap();
    assert_eq!(plan.inputs().len(), 36 * 36);
    let mut visits = 0;
    let mut batches = 0;
    let mut peak = 0;
    let result = plan
        .execute(
            |_| Ok::<_, ()>(Vec::new()),
            |batch| {
                batches += 1;
                peak = peak.max(batch.len());
                for window in batch {
                    visits += 1;
                    let source = window.source();
                    for column in window.columns() {
                        column.push(source);
                    }
                }
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(visits, 34 * 34);
    let mut covered = 0;
    for (at, history) in result {
        let complete = (-16..16).contains(&at.0) && (-16..16).contains(&at.1);
        assert_eq!(plan.check_target(at).is_ok(), complete);
        if complete {
            covered += 1;
            assert_eq!(history, square(at, 1));
        } else {
            assert!(history.len() < 9);
        }
    }
    assert_eq!(covered, 1024);
    assert!(peak > 1 && batches < visits);
    eprintln!("{visits} sources, {batches} batches, {peak} disjoint windows at peak");
}
