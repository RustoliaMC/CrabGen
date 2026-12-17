//! Synthetic stopped worlds only.

use super::{
    Cancellation, ChunkPos, Dimension, Error, Plan, Record, STORES, Session, Store, payload,
    position,
};
use crate::{
    profile::WorldSettings,
    save::{
        GENERATION, LEVEL, fresh,
        journal::{
            self, Operation, Recovery,
            tests::{FAIL, FAIL_AT, fixture, record},
        },
        session::Status,
    },
};
use crabgen_anvil::{Limits, Region};
use crabgen_nbt::{Tag, decode, encode, encode_gzip};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const NEW: ChunkPos = ChunkPos::new(-17, 7);
const FULL: ChunkPos = ChunkPos::new(-1, 1);
const PARTIAL: ChunkPos = ChunkPos::new(-2, 2);
const EMPTY_SLOT: ChunkPos = ChunkPos::new(-9, 9);

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let data = fresh::metadata(WorldSettings::normal(9876), "Append fixture", [0, 75, 0]).unwrap();
    fs::create_dir_all(root.join("data/minecraft")).unwrap();
    for (name, document) in [(LEVEL, data.level), (GENERATION, data.generation)] {
        fs::write(
            root.join(name),
            encode_gzip(&document, crabgen_nbt::Limits::default()).unwrap(),
        )
        .unwrap();
    }
    temp
}

fn input(pos: ChunkPos) -> Record {
    Record {
        position: [pos.x, pos.z],
        terrain: record(Store::Terrain, pos),
        points: (pos != PARTIAL).then(|| record(Store::Poi, pos)),
        entities: (pos != PARTIAL).then(|| record(Store::Entities, pos)),
        carts: 0,
        guardians: 0,
        residents: 0,
        creatures: 0,
    }
}

fn change(record: &mut Record, key: &str, value: Tag) {
    let limits = crabgen_nbt::Limits::default();
    let mut doc = decode(&record.terrain, limits).unwrap();
    doc.root.insert(key.to_owned(), value);
    record.terrain = encode(&doc, limits).unwrap();
}

fn oversized(pos: ChunkPos) -> Record {
    let mut data = input(pos);
    let mut bytes = Vec::with_capacity(1_100_000);
    let mut state = 0x4ac1_475a_4876_451d_u64;
    for _ in 0..137_500 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }
    change(&mut data, "opaque", Tag::ByteArray(bytes));
    data
}

fn region(root: &Path, store: Store) -> PathBuf {
    root.join(DIM.directory())
        .join(store.directory())
        .join(NEW.region().file_name())
}

fn assert_record(root: &Path, expected: &Record) {
    for store in STORES {
        let path = region(root, store);
        let actual = if path.exists() {
            Region::open(path)
                .unwrap()
                .read(position(expected), Limits::default())
                .unwrap()
        } else {
            None
        };
        assert_eq!(actual.as_deref(), payload(expected, store));
    }
}

fn preview<'a>(session: &Session, inputs: impl IntoIterator<Item = &'a Record>) -> Plan<'a> {
    Plan::new(session, DIM, inputs, 987, &Cancellation::default()).unwrap()
}

#[test]
fn fresh_stores_publish_one_replayable_receipt_without_touching_metadata() {
    let temp = world();
    let root = temp.path();
    let metadata = || [LEVEL, GENERATION].map(|name| fs::read(root.join(name)).unwrap());
    let before = metadata();
    let mut session = Session::acquire(root).unwrap();
    let data = input(NEW);
    let plan = preview(&session, [&data]);
    assert_eq!(plan.summary().inserted, 1);
    assert!(!root.join("dimensions").exists());
    let receipt = plan
        .apply(&mut session, &Cancellation::default())
        .unwrap()
        .unwrap();
    assert_eq!(receipt.token, plan.token());
    assert_eq!(receipt.operation, Operation::Append);
    assert_eq!(receipt.appended.as_deref(), Some(plan.masks()));
    assert_eq!(receipt.summary.before_bytes, 0);
    assert!(receipt.summary.after_bytes > 3 * 8192);
    drop(session);
    let mut session = Session::acquire(root).unwrap();
    assert_eq!(
        journal::recover(&mut session).unwrap(),
        Recovery::Committed(receipt.clone())
    );
    receipt.acknowledge(&mut session).unwrap();
    assert_record(root, &data);
    assert_eq!(session.slot(DIM, NEW).unwrap(), Status::Full);
    assert_eq!(session.slot(DIM, EMPTY_SLOT).unwrap(), Status::Absent);
    let repeated = preview(&session, [&data]);
    assert_eq!(repeated.summary().skipped_full, 1);
    assert_eq!(
        repeated
            .apply(&mut session, &Cancellation::default())
            .unwrap(),
        None
    );
    assert_eq!(metadata(), before);
}

#[test]
fn existing_full_and_matching_partial_are_skipped_and_neighbors_retained() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let mut other = input(FULL);
    change(&mut other, "different", Tag::Long(42));
    other.points = None;
    let data = input(NEW);
    let prior = input(PARTIAL);
    let plan = preview(&session, [&prior, &other, &data]);
    let summary = plan.summary();
    assert_eq!(
        [
            summary.inserted,
            summary.promoted,
            summary.skipped_full,
            summary.unchanged_partial
        ],
        [1, 0, 1, 1]
    );
    assert_eq!(
        plan.token(),
        preview(&session, [&data, &other, &prior]).token()
    );
    let receipt = plan
        .apply(&mut session, &Cancellation::default())
        .unwrap()
        .unwrap();
    receipt.acknowledge(&mut session).unwrap();
    for expected in [input(FULL), prior, data, input(ChunkPos::new(-32, 1))] {
        assert_record(root, &expected);
    }
    for store in STORES {
        let file = Region::open(region(root, store)).unwrap();
        assert_eq!(file.timestamp(FULL).unwrap(), 123);
        assert!(file.entry(FULL).unwrap().unwrap().external);
        assert_eq!(file.timestamp(NEW).unwrap(), 987);
    }
}

#[test]
fn advancing_partial_requires_exact_previous_terrain_and_optional_stores() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    let previous = input(PARTIAL);
    let mut next = input(PARTIAL);
    change(&mut next, "status", Tag::String("minecraft:full".into()));
    next.entities = Some(record(Store::Entities, PARTIAL));
    let mut wrong = input(PARTIAL);
    wrong.points = Some(record(Store::Poi, PARTIAL));
    assert!(matches!(
        Plan::new(&session, DIM, [&next], 0, &stop),
        Err(Error::Baseline(PARTIAL))
    ));
    assert!(matches!(
        Plan::with_baselines(&session, DIM, [&next], [&wrong], 0, &stop),
        Err(Error::Baseline(PARTIAL))
    ));
    change(&mut wrong, "different", Tag::Int(1));
    assert!(matches!(
        Plan::with_baselines(&session, DIM, [&wrong], [&previous], 0, &stop),
        Err(Error::Stage(PARTIAL))
    ));
    assert!(!journal::pending(root).unwrap());
    let plan = Plan::with_baselines(&session, DIM, [&next], [&previous], 0, &stop).unwrap();
    assert_eq!(plan.summary().promoted, 1);
    let receipt = plan.apply(&mut session, &stop).unwrap().unwrap();
    receipt.acknowledge(&mut session).unwrap();
    assert_record(root, &next);
    assert_eq!(session.slot(DIM, PARTIAL).unwrap(), Status::Full);
}

#[test]
fn invalid_duplicates_malformed_data_and_stale_inputs_fail_before_publication() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    let data = input(NEW);
    assert!(matches!(
        Plan::new(&session, DIM, [], 0, &stop),
        Err(Error::Empty)
    ));
    assert!(matches!(
        Plan::new(&session, DIM, [&data, &data], 0, &stop),
        Err(Error::Target(NEW))
    ));
    let mut wrong = input(ChunkPos::new(0, 0));
    assert!(matches!(
        Plan::new(&session, DIM, [&data, &wrong], 0, &stop),
        Err(Error::Target(_))
    ));
    wrong.position = data.position;
    assert!(matches!(
        Plan::new(&session, DIM, [&wrong], 0, &stop),
        Err(Error::Session(_))
    ));
    let plan = preview(&session, [&data]);
    let path = region(root, Store::Poi);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(
        plan.apply(&mut session, &stop),
        Err(Error::Changed(_))
    ));
    assert!(!journal::pending(root).unwrap());
    assert_eq!(session.slot(DIM, NEW).unwrap(), Status::Absent);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn interrupted_large_additions_roll_back_new_sidecars_on_both_kinds_of_store() {
    let data = oversized(NEW);
    for temp in [world(), fixture()] {
        let root = temp.path();
        let old = || STORES.map(|store| fs::read(region(root, store)).ok());
        let before = old();
        let mut session = Session::acquire(root).unwrap();
        let plan = preview(&session, [&data]);
        FAIL_AT.set(Some("committed"));
        let result = plan.apply(&mut session, &Cancellation::default());
        assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
        assert_eq!(FAIL_AT.get(), None);
        let external = region(root, Store::Terrain).with_file_name("c.-17.7.mcc");
        assert!(external.is_file());
        assert_record(root, &data);
        drop(session);
        let mut session = Session::acquire(root).unwrap();
        // Interrupt the outer rollback once and retry using the same marker.
        FAIL.set(Some(1));
        assert!(matches!(
            journal::recover(&mut session),
            Err(Error::Io { .. })
        ));
        assert_eq!(journal::recover(&mut session).unwrap(), Recovery::Restored);
        assert_eq!(old(), before);
        assert!(!external.exists());
        assert_eq!(session.slot(DIM, NEW).unwrap(), Status::Absent);
    }
}

#[test]
#[ignore = "exhaustive synchronous filesystem faults"]
fn interrupt_creation_publication_and_acknowledgment_at_each_boundary() {
    for step in 0..100 {
        let temp = world();
        let root = temp.path();
        let data = input(NEW);
        let mut session = Session::acquire(root).unwrap();
        let plan = preview(&session, [&data]);
        FAIL.set(Some(step));
        let result = plan
            .apply(&mut session, &Cancellation::default())
            .and_then(|receipt| receipt.unwrap().acknowledge(&mut session));
        let remaining = FAIL.replace(None);
        drop(session);
        let mut session = Session::acquire(root).unwrap();
        if remaining.is_some() {
            result.unwrap();
            assert!(step >= 20);
            assert_record(root, &data);
            assert_eq!(journal::recover(&mut session).unwrap(), Recovery::Clean);
            eprintln!("Verified {step} additive group boundaries");
            return;
        }
        assert!(
            matches!(result, Err(Error::Io { .. })),
            "step {step}: {result:?}"
        );
        match journal::recover(&mut session).unwrap() {
            Recovery::Committed(receipt) => {
                assert_eq!(receipt.token, plan.token());
                receipt.acknowledge(&mut session).unwrap();
                assert_record(root, &data);
            }
            Recovery::Clean if session.slot(DIM, NEW).unwrap() == Status::Full => {
                assert_record(root, &data);
            }
            Recovery::Clean | Recovery::Discarded | Recovery::Restored => {
                for store in STORES {
                    assert!(!region(root, store).exists());
                }
            }
        }
        assert_eq!(journal::recover(&mut session).unwrap(), Recovery::Clean);
    }
    panic!("additive publication fault range exhausted");
}

#[test]
fn mixed_existing_and_missing_stores_preserve_the_unselected_partial() {
    let temp = world();
    let root = temp.path();
    let partial = input(PARTIAL);
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    let first = preview(&session, [&partial])
        .apply(&mut session, &stop)
        .unwrap()
        .unwrap();
    first.acknowledge(&mut session).unwrap();
    assert!(!region(root, Store::Entities).exists());
    assert!(!region(root, Store::Poi).exists());
    let large = oversized(NEW);
    let plan = preview(&session, [&large]);
    let receipt = plan.apply(&mut session, &stop).unwrap().unwrap();
    receipt.acknowledge(&mut session).unwrap();
    assert_record(root, &large);
    assert_record(root, &partial);
    assert!(
        Region::open(region(root, Store::Terrain))
            .unwrap()
            .entry(NEW)
            .unwrap()
            .unwrap()
            .external
    );
    assert_eq!(
        session.slot(DIM, PARTIAL).unwrap(),
        Status::Partial("minecraft:terrain".into())
    );
}

#[test]
fn rollback_checks_new_file_identity_before_removing_any_store() {
    let temp = world();
    let root = temp.path();
    let data = input(NEW);
    let mut session = Session::acquire(root).unwrap();
    let plan = preview(&session, [&data]);
    FAIL_AT.set(Some("committed"));
    assert!(matches!(
        plan.apply(&mut session, &Cancellation::default()),
        Err(Error::Io { .. })
    ));
    let path = region(root, Store::Terrain);
    let detached = root.join("saved-reference");
    fs::rename(&path, &detached).unwrap();
    fs::copy(&detached, &path).unwrap();
    assert!(matches!(
        journal::recover(&mut session),
        Err(Error::Changed(_))
    ));
    assert_record(root, &data);
    fs::rename(&detached, &path).unwrap();
    assert_eq!(journal::recover(&mut session).unwrap(), Recovery::Restored);
    assert_eq!(session.slot(DIM, NEW).unwrap(), Status::Absent);
}
