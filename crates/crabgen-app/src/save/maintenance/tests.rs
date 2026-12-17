//! Synthetic stopped saves only.
use super::{Error, io_error};
use std::{cell::Cell, io, path::Path};
thread_local! {
    static INSTALL:Cell<Option<u8>>=const{Cell::new(None)};
}

pub(super) fn before_install(path: &Path) -> Result<(), Error> {
    if let Some(value) = INSTALL.get() {
        INSTALL.set(value.checked_sub(1));
        if value == 0 {
            return Err(io_error(path)(io::Error::other("interrupted checkpoint")));
        }
    }
    Ok(())
}

use super::{
    Cancellation, Dimension, Operation, Plan, Progress, Session, Side, Store, pending, recover,
    session::Status,
};
use crate::{
    profile::WorldSettings,
    save::{GENERATION, LEVEL, fresh, journal},
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{fs, path::PathBuf};
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const WORK: &str = ".crabgen-maintenance";

fn pos(x: i32) -> ChunkPos {
    ChunkPos::new(x, 0)
}
fn path(root: &Path, store: Store, x: i32) -> PathBuf {
    root.join(DIM.directory())
        .join(store.directory())
        .join(pos(x).region().file_name())
}

fn terrain(x: i32) -> Compound {
    let palette = |name: &str| {
        Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(TagType::String, vec![Tag::String(name.into())]),
        )]))
    };
    let sections = (-4..20)
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), palette("minecraft:air")),
                ("biomes".into(), palette("minecraft:plains")),
            ]))
        })
        .collect();
    let status = if x == 5 {
        "minecraft:terrain"
    } else {
        "minecraft:full"
    };
    let mut root = Compound::from([
        ("xPos".into(), Tag::Int(x)),
        ("zPos".into(), Tag::Int(0)),
        ("yPos".into(), Tag::Int(-4)),
        ("status".into(), Tag::String(status.into())),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ]);
    let time = match x {
        -1 | 0 => Tag::Long(10),
        1 => Tag::Long(11),
        2 => return root,
        3 => Tag::Long(-1),
        4 => Tag::Int(0),
        _ => Tag::Long(0),
    };
    root.insert("InhabitedTime".into(), time);
    root
}

fn store(root: &Path, kind: Store, positions: &[i32]) {
    let region = path(root, kind, positions[0]);
    fs::create_dir_all(region.parent().unwrap()).unwrap();
    let mut writer = RegionWriter::create(&region).unwrap();
    for &x in positions {
        let mut root = match kind {
            Store::Terrain => terrain(x),
            Store::Entities => Compound::from([
                ("Position".into(), Tag::IntArray(vec![x, 0])),
                ("Entities".into(), Tag::List(TagType::Compound, vec![])),
            ]),
            Store::Poi => Compound::from([("Sections".into(), Tag::Compound(Compound::new()))]),
        };
        root.insert("DataVersion".into(), Tag::Int(5136));
        let bytes = encode(
            &Document {
                name: String::new(),
                root,
            },
            Limits::default(),
        )
        .unwrap();
        writer
            .write(pos(x), 123, Compression::Zlib, &bytes)
            .unwrap();
    }
    writer.finish().unwrap();
    let mut bytes = fs::read(&region).unwrap();
    bytes.extend_from_slice(&[0xab; 4096]);
    fs::write(region, bytes).unwrap();
}

fn fixture() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let metadata = fresh::metadata(
        WorldSettings::normal(921),
        "Maintenance fixture",
        [0, 70, 0],
    )
    .unwrap();
    fs::create_dir_all(root.join("data/minecraft")).unwrap();
    for (name, document) in [(LEVEL, metadata.level), (GENERATION, metadata.generation)] {
        fs::write(
            root.join(name),
            encode_gzip(&document, Limits::default()).unwrap(),
        )
        .unwrap();
    }
    store(root, Store::Terrain, &[-1]);
    store(root, Store::Terrain, &[0, 1, 2, 3, 4, 5]);
    store(root, Store::Terrain, &[32]);
    store(root, Store::Entities, &[-1]);
    store(root, Store::Poi, &[32]);
    temp
}

fn trim(side: Side, ceiling: Option<u64>) -> Operation {
    Operation::Trim {
        selection: Selection::centered(Shape::Square, [8, 8], Size::Side(16)).unwrap(),
        side,
        max_inhabited_time: ceiling,
    }
}

fn preview(root: &Path, operation: Operation) -> Plan {
    Plan::preview(root, DIM, operation, &Cancellation::default()).unwrap()
}

fn targets(plan: &Plan) -> Vec<i32> {
    plan.groups()
        .iter()
        .flat_map(super::Group::chunks)
        .map(|p| p.x)
        .collect()
}

fn run(session: &mut Session, plan: &Plan) -> Progress {
    plan.apply(session, plan.token(), &Cancellation::default(), |_| {})
        .unwrap()
}

#[test]
fn inclusive_threshold_and_exact_masks_skip_unknown_times_and_partial_records() {
    let temp = fixture();
    let root = temp.path();
    let plan = preview(root, trim(Side::Outside, Some(10)));
    assert_eq!(targets(&plan), [-1, 32]);
    let counts = plan.summary();
    assert_eq!(
        [
            counts.groups,
            counts.files,
            counts.chunks,
            counts.records,
            counts.removed_chunks,
            counts.deletions,
            counts.unknown_time,
            counts.partial
        ],
        [2, 4, 2, 4, 2, 4, 3, 1]
    );
    assert_eq!(counts.reclaimed_bytes(), 8 * 4096);
    assert_eq!(plan.groups()[0].stores, [Store::Terrain, Store::Entities]);
    assert_eq!(plan.groups()[1].stores, [Store::Terrain, Store::Poi]);
    assert_eq!(targets(&preview(root, trim(Side::Inside, Some(10)))), [0]);
    assert_eq!(targets(&preview(root, trim(Side::Outside, Some(0)))), [32]);
    let no_filter = preview(root, trim(Side::Outside, None));
    assert_eq!(targets(&no_filter), [-1, 1, 2, 3, 4, 32]);
    assert_eq!(no_filter.summary().unknown_time, 0);
    assert_ne!(
        plan.token(),
        preview(root, trim(Side::Outside, Some(9))).token()
    );
    assert_ne!(
        preview(root, trim(Side::Outside, Some(0))).token(),
        preview(root, trim(Side::Outside, Some(1))).token()
    );
    assert!(!root.join("session.lock").exists());
    assert!(!root.join(WORK).exists());
}

#[test]
fn empty_dimension_and_empty_selection_result_never_touch_the_workspace() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let plan = Plan::preview(
        root,
        Dimension::End,
        Operation::Compact,
        &Cancellation::default(),
    )
    .unwrap();
    assert_eq!(run(&mut session, &plan).total, 0);
    let filtered = preview(root, trim(Side::Inside, Some(9)));
    assert_eq!(run(&mut session, &filtered).completed, 0);
    assert!(!root.join(WORK).exists());
    assert!(!root.join(Dimension::End.directory()).exists());
}

#[test]
fn full_preflight_checks_even_skipped_groups_before_any_mutation() {
    let temp = fixture();
    let root = temp.path();
    let plan = preview(root, trim(Side::Outside, Some(10)));
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    assert!(matches!(
        plan.apply(&mut session, [0; 32], &stop, |_| {}),
        Err(Error::Approval)
    ));
    let skipped = path(root, Store::Terrain, 0);
    let mut bytes = fs::read(&skipped).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(skipped, bytes).unwrap();
    assert!(matches!(
        plan.apply(&mut session, plan.token(), &stop, |_| {}),
        Err(Error::Approval)
    ));
    assert_eq!(session.slot(DIM, pos(-1)).unwrap(), Status::Full);
    assert!(!root.join(WORK).exists());
}

#[test]
fn compact_reclaims_all_spare_sectors_and_preserves_terrain() {
    let temp = fixture();
    let root = temp.path();
    let plan = preview(root, Operation::Compact);
    assert_eq!(targets(&plan), [-1, 0, 1, 2, 3, 4, 5, 32]);
    assert_eq!(plan.summary().reclaimed_bytes(), 5 * 4096);
    let mut session = Session::acquire(root).unwrap();
    let result = run(&mut session, &plan);
    assert_eq!(result.completed, 3);
    assert_eq!(result.reclaimed_bytes, 5 * 4096);
    assert_eq!(result.removed_chunks, 0);
    assert_eq!(
        session.slot(DIM, pos(5)).unwrap(),
        Status::Partial("minecraft:terrain".into())
    );
    assert_eq!(
        preview(root, Operation::Compact)
            .summary()
            .reclaimed_bytes(),
        0
    );
    assert!(!pending(root).unwrap());
}

#[test]
fn cancellation_keeps_the_committed_prefix_and_requires_new_confirmation() {
    let temp = fixture();
    let root = temp.path();
    let operation = trim(Side::Outside, Some(10));
    let plan = preview(root, operation);
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    let mut seen = Vec::new();
    let progress = plan
        .apply(&mut session, plan.token(), &stop, |p| {
            seen.push(p);
            stop.cancel();
        })
        .unwrap();
    assert_eq!(seen, [progress]);
    assert_eq!(
        [progress.completed, progress.total, progress.removed_chunks],
        [1, 2, 1]
    );
    assert_eq!(session.slot(DIM, pos(-1)).unwrap(), Status::Absent);
    assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Full);
    assert_eq!(recover(&mut session).unwrap(), None);
    let next = preview(root, operation);
    assert_eq!(targets(&next), [32]);
    assert_ne!(plan.token(), next.token());
    assert!(matches!(
        next.apply(&mut session, plan.token(), &Cancellation::default(), |_| {}),
        Err(Error::Approval)
    ));
    assert_eq!(run(&mut session, &next).completed, 1);
    assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Absent);
    assert_eq!(session.slot(DIM, pos(0)).unwrap(), Status::Full);
    assert_eq!(
        fs::read_dir(root.join(WORK).join("history"))
            .unwrap()
            .count(),
        2
    );
    assert!(!pending(root).unwrap());
}

#[test]
fn recovery_refuses_an_unrelated_standalone_journal() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let plan = journal::Plan::compact(root, DIM, pos(0).region()).unwrap();
    let receipt = plan
        .apply(&mut session, plan.token(), &Cancellation::default())
        .unwrap();
    assert!(pending(root).unwrap());
    assert!(matches!(recover(&mut session), Err(Error::Unowned(_))));
    assert_eq!(
        journal::recover(&mut session).unwrap(),
        journal::Recovery::Committed(receipt.clone())
    );
    receipt.acknowledge(&mut session).unwrap();
}

#[test]
fn interruptions_before_and_after_recording_one_receipt_never_repeat_a_deletion() {
    for step in 0..=4 {
        let temp = fixture();
        let root = temp.path();
        let operation = trim(Side::Outside, Some(10));
        let plan = preview(root, operation);
        let mut session = Session::acquire(root).unwrap();
        INSTALL.set(Some(step));
        let result = plan.apply(&mut session, plan.token(), &Cancellation::default(), |_| {});
        assert!(
            matches!(result, Err(Error::Io { .. })),
            "step {step}: {result:?}"
        );
        assert_eq!(INSTALL.get(), None);
        assert!(pending(root).unwrap());
        drop(session);
        let mut session = Session::acquire(root).unwrap();
        let restored = recover(&mut session).unwrap();
        if step == 0 {
            assert_eq!(restored, None);
            assert_eq!(session.slot(DIM, pos(-1)).unwrap(), Status::Full);
        } else {
            let progress = restored.unwrap();
            assert_eq!(
                [progress.completed, progress.total, progress.removed_chunks],
                [1, 2, 1]
            );
            assert_eq!(progress.token, plan.token());
            assert_eq!(session.slot(DIM, pos(-1)).unwrap(), Status::Absent);
            assert_eq!(
                fs::read_dir(root.join(WORK).join("history"))
                    .unwrap()
                    .count(),
                1
            );
        }
        assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Full);
        assert_eq!(recover(&mut session).unwrap(), None);
        assert!(!pending(root).unwrap());
    }
}

#[test]
fn malformed_checkpoint_blocks_replay_and_keeps_the_commit_receipt() {
    let temp = fixture();
    let root = temp.path();
    let plan = preview(root, trim(Side::Inside, None));
    let mut session = Session::acquire(root).unwrap();
    INSTALL.set(Some(1));
    assert!(
        plan.apply(&mut session, plan.token(), &Cancellation::default(), |_| {})
            .is_err()
    );
    let active = root.join(WORK).join("active");
    let bytes = fs::read(&active).unwrap();
    fs::write(&active, &bytes[..bytes.len() - 1]).unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Invalid(_))));
    assert!(journal::pending(root).unwrap());
    fs::write(&active, bytes).unwrap();
    assert_eq!(recover(&mut session).unwrap().unwrap().removed_chunks, 1);
    assert_eq!(session.slot(DIM, pos(0)).unwrap(), Status::Absent);
    assert_eq!(session.slot(DIM, pos(1)).unwrap(), Status::Full);
}

#[test]
fn acknowledged_history_conflict_blocks_retiring_a_previous_group() {
    let temp = fixture();
    let root = temp.path();
    let plan = preview(root, trim(Side::Outside, Some(10)));
    let mut session = Session::acquire(root).unwrap();
    INSTALL.set(Some(4));
    assert!(
        plan.apply(&mut session, plan.token(), &Cancellation::default(), |_| {})
            .is_err()
    );
    assert!(!journal::pending(root).unwrap());
    let history = fs::read_dir(root.join(WORK).join("history"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let bytes = fs::read(&history).unwrap();
    fs::write(&history, &bytes[..bytes.len() - 1]).unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Invalid(_))));
    assert!(pending(root).unwrap());
    fs::write(&history, bytes).unwrap();
    assert_eq!(recover(&mut session).unwrap().unwrap().completed, 1);
    assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Full);
}
