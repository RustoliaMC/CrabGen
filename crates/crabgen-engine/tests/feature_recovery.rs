//! Recovery consumers use only the public engine surface.
#![cfg(test)]
#![cfg(feature = "java-26-3")]

use crabgen_engine::{
    ChunkPos, ErrorClass, Retry,
    feature_263::{
        FeatureStep, FeatureWindow, PlanError, RecoveryError, RecoveryLimit, RecoveryLimits,
        RecoveryPlan, RunError, Update, Writers,
    },
};
use std::collections::{HashMap, HashSet};

const LIMITS: RecoveryLimits = RecoveryLimits {
    max_history: 256,
    max_sources: 128,
    max_inputs: 512,
};
const A: ChunkPos = ChunkPos(-4, -32);
const B: ChunkPos = ChunkPos(-2, -32);
const C: ChunkPos = ChunkPos(0, -32);
const REMOTE: ChunkPos = ChunkPos(51, 5);
const EAST: ChunkPos = ChunkPos(1, -32);
const WEST: ChunkPos = ChunkPos(-5, -32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Column {
    value: i32,
    marks: Vec<i32>,
    pending: Vec<(ChunkPos, i32)>,
}

type Store = HashMap<ChunkPos, (Writers, Column)>;

// A write on the eastern edge depends on a previous source's western input.
// The two marks are deliberately identical. Their order and count matter.
fn place(batch: &mut [FeatureWindow<'_, Column>]) {
    for window in batch.iter_mut().rev() {
        let source = window.source();
        let [_, _, _, west, _, east, _, _, _] = window.columns();
        east.value = west.value + 1;
        east.marks.extend([east.value, east.value]);
        east.pending.push((source, east.value));
    }
}

fn append(store: &mut Store, log: &mut Vec<ChunkPos>, sources: &[ChunkPos]) {
    let step = FeatureStep::new(sources, |at| Ok::<_, ()>(mask(store, at))).unwrap();
    let updates = step
        .execute(
            |at, _| Ok::<_, ()>(store.get(&at).map_or_default(|e| e.1.clone())),
            |batch| {
                place(batch);
                Ok(())
            },
        )
        .unwrap();
    for u in updates {
        store.insert(u.position, (u.writers, u.value));
    }
    log.extend_from_slice(step.accepted_sources());
}

fn mask(store: &Store, at: ChunkPos) -> Writers {
    store
        .get(&at)
        .map_or_else(Writers::default, |entry| entry.0)
}

fn recover(plan: &RecoveryPlan) -> Vec<Update<Column>> {
    let mut loads = HashSet::new();
    let result = plan
        .execute(
            |position| {
                assert!(loads.insert(position));
                Ok::<_, ()>(Column::default())
            },
            |batch| {
                place(batch);
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(loads, plan.read_set().iter().map(|e| e.0).collect());
    result
}

#[test]
fn committed_order_omits_repeats_and_is_independent_of_batch_order() {
    let mut store = Store::new();
    let mut log = vec![];
    append(&mut store, &mut log, &[A, B, C, REMOTE]);
    append(&mut store, &mut log, &[C, B, A]);
    assert_eq!(log, [A, B, C, REMOTE]);
    let targets = [REMOTE, EAST, WEST, ChunkPos(9, 14)];
    let plan =
        RecoveryPlan::new(&log, &targets, LIMITS, |at| Ok::<_, ()>(mask(&store, at))).unwrap();
    assert_eq!(plan.sources(), log);
    let restored = recover(&plan);
    assert_eq!(restored.len(), targets.len());
    for (value, at) in restored.into_iter().zip(targets) {
        assert_eq!(value.position, at);
        assert_eq!(
            (value.writers, value.value),
            store.remove(&at).unwrap_or_default()
        );
    }
}

#[test]
fn earlier_writes_can_propagate_beyond_a_fixed_halo() {
    for (order, expected, depth) in [([A, B, C], &[A, B, C][..], 3), ([C, B, A], &[C][..], 1)] {
        let mut store = Store::new();
        append(&mut store, &mut vec![], &order);
        let plan =
            RecoveryPlan::new(&order, &[EAST], LIMITS, |at| Ok::<_, ()>(mask(&store, at))).unwrap();
        assert_eq!(plan.sources(), expected);
        let result = recover(&plan);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].value, store[&EAST].1);
        assert_eq!(result[0].value.marks, [depth, depth]);
        assert_eq!(result[0].value.pending, [(C, depth)]);
    }
}

#[test]
fn skipped_later_writers_still_count_in_scratch_metadata() {
    let mut store = Store::new();
    append(&mut store, &mut vec![], &[A, B]);
    let read = |at| Ok::<_, ()>(mask(&store, at));
    let plan = RecoveryPlan::new(&[A, B], &[WEST], LIMITS, read).unwrap();
    assert_eq!(plan.sources(), [A]);
    let shared = ChunkPos(-3, -32);
    assert!(plan.read_set().contains(&(shared, store[&shared].0)));
    assert_eq!(store[&shared].0.bits().count_ones(), 2);
    assert_eq!(recover(&plan).len(), 1);
    // WEST alone cannot detect that B was omitted. Its eastern peer can.
    let error = RecoveryPlan::new(&[A], &[WEST], LIMITS, read).unwrap_err();
    assert_eq!(error.class(), ErrorClass::StaleDependencies);
    assert_eq!(error.class().retry(), Retry::Refresh);
    assert!(matches!(error, RecoveryError::Conflict { .. }));
}

#[test]
fn limits_and_malformed_positions_fail_before_mask_reads() {
    let rejected = |history: &[ChunkPos], requested: &[ChunkPos], limits| {
        let result = RecoveryPlan::new(history, requested, limits, |_| -> Result<Writers, ()> {
            panic!("unexpected metadata read")
        });
        let error = result.unwrap_err();
        assert_eq!(error.class(), ErrorClass::InvalidInput);
        error
    };
    assert!(matches!(rejected(&[], &[], LIMITS), RecoveryError::Empty));
    assert!(matches!(
        rejected(&[], &[WEST, WEST], LIMITS),
        RecoveryError::Duplicate(WEST)
    ));
    assert!(matches!(
        rejected(&[A, REMOTE, REMOTE], &[EAST], LIMITS),
        RecoveryError::Plan(PlanError::Duplicate(REMOTE))
    ));
    for p in [ChunkPos(i32::MIN, 0), ChunkPos(-1, i32::MAX)] {
        for error in [rejected(&[p], &[WEST], LIMITS), rejected(&[], &[p], LIMITS)] {
            assert!(matches!(error, RecoveryError::Plan(PlanError::Bounds(at)) if at == p));
        }
    }
    let limits = RecoveryLimits {
        max_history: 3,
        max_sources: 3,
        max_inputs: 21,
    };
    for (resource, budget) in [
        (
            RecoveryLimit::History,
            RecoveryLimits {
                max_history: 2,
                ..limits
            },
        ),
        (
            RecoveryLimit::Sources,
            RecoveryLimits {
                max_sources: 2,
                ..limits
            },
        ),
        (
            RecoveryLimit::Inputs,
            RecoveryLimits {
                max_inputs: 20,
                ..limits
            },
        ),
    ] {
        assert!(
            matches!(rejected(&[A,B,C], &[EAST], budget), RecoveryError::Limit(r) if r == resource)
        );
    }
    let mut store = Store::new();
    append(&mut store, &mut vec![], &[A, B, C]);
    let plan = RecoveryPlan::new(&[A, B, C], &[EAST], limits, |at| {
        Ok::<_, ()>(mask(&store, at))
    })
    .unwrap();
    assert_eq!(plan.read_set().len(), 21);
}

#[test]
fn cancel_or_fail_discards_all_staged_values_including_pristine_targets() {
    let order = [A, B, C];
    let request = [EAST, REMOTE];
    let mut store = Store::new();
    append(&mut store, &mut vec![], &order);
    let failed = RecoveryPlan::new(&order, &request, LIMITS, |_| Err("offline")).unwrap_err();
    assert_eq!(failed.class(), ErrorClass::GenerationFailure);
    assert!(matches!(
        failed,
        RecoveryError::Read {
            position: EAST,
            source: "offline"
        }
    ));
    let plan =
        RecoveryPlan::new(&order, &request, LIMITS, |at| Ok::<_, ()>(mask(&store, at))).unwrap();
    let failed = plan.execute(
        |at| {
            if at == C {
                Err("missing")
            } else {
                Ok(Column::default())
            }
        },
        |_| panic!("placement began before all inputs were available"),
    );
    assert!(matches!(failed, Err(RunError::Load { position: C, .. })));
    let canceled = plan.execute(
        |_| Ok(Column::default()),
        |batch| {
            place(batch);
            if batch[0].source() == C {
                Err("canceled")
            } else {
                Ok(())
            }
        },
    );
    assert!(matches!(canceled, Err(RunError::Placement("canceled"))));
    let restored = recover(&plan);
    assert_eq!(restored[0].value, store[&EAST].1);
    assert_eq!(restored[1].value, Column::default());
    assert_eq!(restored[1].writers, Writers::default());
}

#[test]
fn verified_pristine_receivers_restore_without_visits() {
    let plan =
        RecoveryPlan::new(&[], &[WEST], LIMITS, |_| Ok::<_, ()>(Writers::default())).unwrap();
    assert_eq!(plan.sources(), []);
    let result = plan
        .execute(Ok::<_, ()>, |_| panic!("unexpected placement"))
        .unwrap();
    assert_eq!(result[0].position, WEST);
    assert_eq!(result[0].value, WEST);
}

// These are coordinate sequences extracted from verified stock JFR events.
// This test checks dependency recovery with synthetic effects. The host
// replay checks the real feature callbacks against the same visit orders.
#[test]
#[ignore = "requires CRABGEN_ORDER_263 after live263_order.py --verify"]
fn recorded_forest_orders_restore_eastward_inputs() {
    let evidence = std::path::PathBuf::from(std::env::var_os("CRABGEN_ORDER_263").unwrap());
    for trial in ["01-frozen", "02-frozen"] {
        let text = std::fs::read_to_string(evidence.join(trial).join("order.txt")).unwrap();
        let mut cold = Vec::new();
        for row in text.lines() {
            let (x, z) = row.split_once(' ').unwrap();
            let at = ChunkPos(x.parse().unwrap(), z.parse().unwrap());
            assert!((0..=6).contains(&at.0) && (-15..=-9).contains(&at.1));
            cold.push(at);
        }
        assert_eq!(cold.len(), 49);
        let mut full = Store::new();
        let mut log = Vec::new();
        append(&mut full, &mut log, &cold);
        assert_eq!(full.len(), 81);
        let edge = (-16..=-8)
            .flat_map(|z| [ChunkPos(6, z), ChunkPos(7, z)])
            .collect::<Vec<_>>();
        let plan =
            RecoveryPlan::new(&log, &edge, LIMITS, |at| Ok::<_, ()>(mask(&full, at))).unwrap();
        let mut rebuilt = Store::new();
        for update in recover(&plan) {
            let at = update.position;
            assert_eq!(update.writers, full[&at].0);
            assert_eq!(update.value, full[&at].1);
            rebuilt.insert(at, (update.writers, update.value));
        }
        assert_eq!(rebuilt.len(), 18);
        let east: Vec<_> = (-15..=-9).map(|z| ChunkPos(7, z)).collect();
        let mut resumed = log.clone();
        append(&mut full, &mut log, &east);
        append(&mut rebuilt, &mut resumed, &east);
        assert_eq!(log, resumed);
        assert_eq!(rebuilt.len(), 27);
        for (at, entry) in rebuilt {
            assert_eq!(entry, full[&at]);
        }
        let all: Vec<_> = full.keys().copied().collect();
        assert_eq!(all.len(), 90);
        let next =
            RecoveryPlan::new(&log, &all, LIMITS, |at| Ok::<_, ()>(mask(&full, at))).unwrap();
        assert_eq!(next.sources(), log);
        for result in recover(&next) {
            assert_eq!((result.writers, result.value), full[&result.position]);
        }
        eprintln!(
            "{trial} recovered 18 receivers with {} visits and {} inputs",
            plan.sources().len(),
            plan.read_set().len()
        );
    }
}
