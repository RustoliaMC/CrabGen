//! Host-side staging of overlapping 26.3 feature requests across a region edge.
#![cfg(test)]
#![cfg(feature = "java-26-3")]

use crabgen_engine::{
    ChunkPos,
    feature_263::{FeatureStep, HistoryError, PlanError, RunError, Update, Writers},
};
use std::collections::{HashMap, HashSet};

// The payload records every placement in the order this column observed it.
type Store = HashMap<ChunkPos, (Writers, Vec<ChunkPos>)>;
const CENTER: ChunkPos = ChunkPos(-1, -32);

fn sources(x: i32) -> Vec<ChunkPos> {
    // A 5×5 destination square needs all writers in the surrounding 7×7.
    (-35..=-29)
        .flat_map(|z| (x - 3..=x + 3).map(move |x| ChunkPos(x, z)))
        .collect()
}

fn prior(store: &Store, at: ChunkPos) -> Writers {
    store
        .get(&at)
        .map_or_else(Writers::default, |entry| entry.0)
}

fn plan(store: &Store, order: &[ChunkPos]) -> FeatureStep {
    let mut reads = HashMap::new();
    let step = FeatureStep::new(order, |at| {
        let writers = prior(store, at);
        assert!(reads.insert(at, writers).is_none());
        Ok::<_, ()>(writers)
    })
    .unwrap();
    let expected: HashSet<_> = order
        .iter()
        .flat_map(|at| at.biome_window().unwrap())
        .collect();
    assert_eq!(reads.keys().copied().collect::<HashSet<_>>(), expected);
    assert_eq!(step.read_set().len(), reads.len());
    assert_eq!(
        step.read_set().iter().copied().collect::<HashMap<_, _>>(),
        reads
    );
    step
}

fn stage(
    step: &FeatureStep,
    store: &Store,
    cancel_after: Option<ChunkPos>,
) -> Result<Vec<Update<Vec<ChunkPos>>>, RunError<&'static str>> {
    let mut loaded = HashSet::new();
    let updates = step.execute(
        |at, mask| {
            assert!(loaded.insert(at));
            let (previous, visits) = store.get(&at).cloned().unwrap_or_default();
            assert_eq!(mask, previous);
            assert!(!mask.is_complete());
            Ok(visits)
        },
        |batch| {
            assert!(!batch.is_empty());
            for window in batch {
                let source = window.source();
                for visits in window.columns() {
                    assert!(!visits.contains(&source));
                    visits.push(source);
                }
                if Some(source) == cancel_after {
                    return Err("cancelled");
                }
            }
            Ok(())
        },
    )?;
    assert_eq!(
        loaded,
        step.inputs().iter().copied().collect::<HashSet<_>>()
    );
    assert_eq!(updates.len(), step.inputs().len());
    for update in &updates {
        assert!(loaded.remove(&update.position));
    }
    assert!(loaded.is_empty());
    Ok(updates)
}

fn install(store: &mut Store, step: &FeatureStep) {
    let updates = stage(step, store, None).unwrap();
    for update in updates {
        store.insert(update.position, (update.writers, update.value));
    }
}

#[test]
fn one_column_move_preserves_order_and_retries_only_the_uncommitted_strip() {
    let mut store = Store::new();
    let west = sources(-1);
    let east = sources(0);
    let initial = plan(&store, &west);
    let overlapping = plan(&store, &east);
    assert_eq!((initial.source_count(), initial.inputs().len()), (49, 81));
    install(&mut store, &initial);
    // Another caller prepared the east view before the west view committed.
    // Its read set is stale and the host must replan before publishing.
    assert!(
        overlapping
            .read_set()
            .iter()
            .any(|&(at, mask)| prior(&store, at) != mask)
    );

    let moved = plan(&store, &east);
    assert_eq!(moved.source_count(), 7);
    assert_eq!(moved.read_set().len(), 81);
    assert_eq!(moved.inputs().len(), 27);
    assert_eq!(
        moved
            .inputs()
            .iter()
            .filter(|&at| !store.contains_key(at))
            .count(),
        9
    );
    assert!(moved.check_target(CENTER).is_ok());
    assert!(moved.check_target(ChunkPos(2, -32)).is_ok());
    assert!(moved.check_target(ChunkPos(3, -32)).is_err());
    assert!(matches!(
        stage(&moved, &store, Some(ChunkPos(3, -32))),
        Err(RunError::Placement("cancelled"))
    ));
    assert!(
        moved
            .read_set()
            .iter()
            .all(|&(at, mask)| prior(&store, at) == mask)
    );
    install(&mut store, &moved);

    // An independent serial history, in first-admission order across the seam.
    let mut expected = Store::new();
    for source in west
        .into_iter()
        .chain(east.iter().copied().filter(|at| at.0 == 3))
    {
        for (i, at) in source.biome_window().unwrap().into_iter().enumerate() {
            let (mask, visits) = expected.entry(at).or_default();
            // A receiver southeast of this source sees its northwest writer.
            *mask = Writers::from_bits(mask.bits() | (1_u16 << (8 - i))).unwrap();
            visits.push(source);
        }
    }
    assert_eq!(store, expected);
    assert_eq!(store.len(), 90);
    assert_eq!(
        store
            .values()
            .filter(|(mask, _)| mask.is_complete())
            .count(),
        30
    );
    let repeat = plan(&store, &east);
    assert_eq!(repeat.source_count(), 0);
    assert_eq!(repeat.read_set().len(), 81);
    assert_eq!(repeat.inputs(), []);
    assert!(repeat.check_target(CENTER).is_ok());
    assert!(stage(&repeat, &store, None).unwrap().is_empty());
}

#[test]
fn missing_history_for_a_single_receiver_blocks_replay() {
    let mut store = Store::new();
    let step = plan(&store, &[CENTER]);
    install(&mut store, &step);
    for missing in CENTER.biome_window().unwrap() {
        let result = FeatureStep::new(&[CENTER], |at| {
            Ok::<_, ()>(if at == missing {
                Writers::default()
            } else {
                prior(&store, at)
            })
        });
        assert!(matches!(
            result,
            Err(HistoryError::Conflict { writer: CENTER })
        ));
    }
}

#[test]
fn last_source_completes_an_earlier_target_only_with_its_prior_payload() {
    let mut order = CENTER.biome_window().unwrap().to_vec();
    order.remove(4);
    let mut store = Store::new();
    let first = plan(&store, &order);
    assert_eq!(
        first.check_target(CENTER),
        Err(PlanError::Incomplete {
            target: CENTER,
            writer: CENTER
        })
    );
    install(&mut store, &first);
    assert_eq!(prior(&store, CENTER).bits(), 0x01ef);
    let last = plan(&store, &[CENTER]);
    last.check_target(CENTER).unwrap();
    let failed = last.execute(
        |at, _| {
            if at == CENTER {
                Err("missing payload")
            } else {
                Ok(())
            }
        },
        |_| Err("unexpected placement"),
    );
    assert!(matches!(
        failed,
        Err(RunError::Load {
            position: CENTER,
            source: "missing payload"
        })
    ));
    install(&mut store, &last);
    order.push(CENTER);
    assert_eq!(store[&CENTER].1, order);
    assert!(prior(&store, CENTER).is_complete());
}

#[test]
fn invalid_masks_and_request_errors_preserve_their_context() {
    assert_eq!(Writers::default().bits(), 0);
    assert!(Writers::from_bits(0x01ff).unwrap().is_complete());
    for bits in [0x0200, 0x8001, u16::MAX] {
        assert!(Writers::from_bits(bits).is_none());
    }
    let empty = |_| Ok::<_, ()>(Writers::default());
    assert!(matches!(
        FeatureStep::new(&[], empty),
        Err(HistoryError::Plan(PlanError::Empty))
    ));
    assert!(matches!(
        FeatureStep::new(&[CENTER, CENTER], empty),
        Err(HistoryError::Plan(PlanError::Duplicate(CENTER)))
    ));
    let edge = ChunkPos(i32::MAX, -1);
    assert!(
        matches!(FeatureStep::new(&[edge], empty), Err(HistoryError::Plan(PlanError::Bounds(at))) if at == edge)
    );
    let failed = FeatureStep::new(&[CENTER], |at| {
        if at == CENTER {
            Err("unavailable")
        } else {
            Ok(Writers::default())
        }
    });
    assert!(matches!(
        failed,
        Err(HistoryError::Read {
            position: CENTER,
            source: "unavailable"
        })
    ));
}

#[test]
fn source_and_target_margins_include_every_fresh_terrain_dependency() {
    let pristine = |_| Ok::<_, ()>(Writers::default());
    for target in [
        ChunkPos(-1_874_989, 1_874_988),
        ChunkPos(1_874_988, -1_874_989),
    ] {
        let sources = target.biome_window().unwrap();
        let step = FeatureStep::new(&sources, pristine).unwrap();
        step.check_target(target).unwrap();
        for &p in step.inputs() {
            assert!(p.biome_window().is_ok());
        }
        for &outer in &[sources[0], sources[8]] {
            assert_eq!(step.check_target(outer), Err(PlanError::Bounds(outer)));
        }
    }
    let invalid = ChunkPos(-1_874_991, 0);
    let rejected = FeatureStep::new(&[invalid], |_| -> Result<Writers, ()> {
        panic!("an inadmissible window cannot read history")
    });
    assert!(matches!(rejected, Err(HistoryError::Plan(PlanError::Bounds(p))) if p == invalid));
    // An otherwise valid source cannot load a mask claiming an impossible visit.
    let bad_mask = FeatureStep::new(&[ChunkPos(-1_874_990, 0)], |p| {
        Ok::<_, ()>(if p == ChunkPos(-1_874_991, -1) {
            Writers::from_bits(1 << 7).unwrap()
        } else {
            Writers::default()
        })
    });
    assert!(matches!(bad_mask, Err(HistoryError::Plan(PlanError::Bounds(p))) if p == invalid));
}
