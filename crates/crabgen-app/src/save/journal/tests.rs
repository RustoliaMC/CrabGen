//! Focused world journal checks using synthetic stopped saves only.
use super::{Error, io_error};
use std::{cell::Cell, io, path::Path};
thread_local! {
    pub(super) static FAIL_AT:Cell<Option<&'static str>>=const{Cell::new(None)};
    pub(super) static FAIL:Cell<Option<usize>>=const{Cell::new(None)};
}

pub(super) fn boundary(path: &Path) -> Result<(), Error> {
    if FAIL_AT
        .get()
        .is_some_and(|target| path.file_name().is_some_and(|name| name == target))
    {
        FAIL_AT.set(None);
        return Err(io_error(path)(io::Error::other("injected marker fault")));
    }
    if let Some(step) = FAIL.get() {
        FAIL.set(step.checked_sub(1));
        if step == 0 {
            return Err(io_error(path)(io::Error::other(
                "injected transaction fault",
            )));
        }
    }
    Ok(())
}

use super::{
    Cancellation, DIRECTORY, Dimension, Operation, Plan, Receipt, Recovery, STORES, Session, Store,
    pending, recover, session::Status,
};
use crate::{
    profile::WorldSettings,
    save::{GENERATION, LEVEL, fresh},
};
use crabgen_anvil::{ChunkPos, Compression, Region, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{fs, path::PathBuf};
use tempfile::{TempDir, tempdir};

const REMOVE: ChunkPos = ChunkPos::new(-1, 1);
const KEEP: ChunkPos = ChunkPos::new(-32, 1);
const PARTIAL: ChunkPos = ChunkPos::new(-2, 2);
const DIM: Dimension = Dimension::Overworld;

fn terrain(pos: ChunkPos) -> Compound {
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
    let status = if pos == PARTIAL {
        "minecraft:terrain"
    } else {
        "minecraft:full"
    };
    Compound::from([
        ("xPos".into(), Tag::Int(pos.x)),
        ("zPos".into(), Tag::Int(pos.z)),
        ("yPos".into(), Tag::Int(-4)),
        ("status".into(), Tag::String(status.into())),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ])
}

pub(super) fn record(store: Store, pos: ChunkPos) -> Vec<u8> {
    let mut root = match store {
        Store::Terrain => terrain(pos),
        Store::Entities => Compound::from([
            ("Position".into(), Tag::IntArray(vec![pos.x, pos.z])),
            ("Entities".into(), Tag::List(TagType::Compound, vec![])),
        ]),
        Store::Poi => Compound::from([("Sections".into(), Tag::Compound(Compound::new()))]),
    };
    root.insert("DataVersion".into(), Tag::Int(5136));
    encode(
        &Document {
            name: String::new(),
            root,
        },
        Limits::default(),
    )
    .unwrap()
}

fn region(root: &Path, store: Store) -> PathBuf {
    root.join(DIM.directory())
        .join(store.directory())
        .join(REMOVE.region().file_name())
}

fn sidecar(root: &Path, store: Store, pos: ChunkPos) -> PathBuf {
    region(root, store).with_file_name(format!("c.{}.{}.mcc", pos.x, pos.z))
}

fn write_store(root: &Path, store: Store) {
    let path = region(root, store);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut writer = RegionWriter::create(&path).unwrap();
    for pos in [REMOVE, KEEP] {
        writer
            .write(pos, 123, Compression::None, &record(store, pos))
            .unwrap();
    }
    if store == Store::Terrain {
        writer
            .write(PARTIAL, 456, Compression::Gzip, &record(store, PARTIAL))
            .unwrap();
    }
    writer.finish().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    for pos in [REMOVE, KEEP] {
        // Exercise small external records without writing multi-megabyte fixtures.
        let entry = Region::open(&path).unwrap().entry(pos).unwrap().unwrap();
        let offset = entry.offset as usize * 4096;
        bytes[offset..offset + 4096].fill(0);
        bytes[offset..offset + 5].copy_from_slice(&[0, 0, 0, 1, 0x83]);
        fs::write(sidecar(root, store, pos), record(store, pos)).unwrap();
    }
    bytes.extend_from_slice(&[0x6f; 4096]);
    fs::write(path, bytes).unwrap();
}

pub(super) fn fixture() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let metadata =
        fresh::metadata(WorldSettings::normal(12345), "Journal fixture", [0, 70, 0]).unwrap();
    fs::create_dir_all(root.join("data/minecraft")).unwrap();
    for (name, document) in [(LEVEL, metadata.level), (GENERATION, metadata.generation)] {
        fs::write(
            root.join(name),
            encode_gzip(&document, Limits::default()).unwrap(),
        )
        .unwrap();
    }
    for store in STORES {
        write_store(root, store);
    }
    temp
}

fn trim(root: &Path) -> Plan {
    Plan::trim(root, DIM, REMOVE.region(), &[REMOVE]).unwrap()
}
fn apply(session: &mut Session, plan: &Plan) -> Receipt {
    plan.apply(session, plan.token(), &Cancellation::default())
        .unwrap()
}

fn verify_trim(session: &Session) {
    assert_eq!(session.slot(DIM, REMOVE).unwrap(), Status::Absent);
    assert_eq!(session.slot(DIM, KEEP).unwrap(), Status::Full);
    assert_eq!(
        session.slot(DIM, PARTIAL).unwrap(),
        Status::Partial("minecraft:terrain".into())
    );
    for store in STORES {
        assert!(!sidecar(session.root(), store, REMOVE).exists());
        assert_eq!(
            fs::read(sidecar(session.root(), store, KEEP)).unwrap(),
            record(store, KEEP)
        );
        let file = Region::open(region(session.root(), store)).unwrap();
        assert_eq!(file.entry(KEEP).unwrap().unwrap().timestamp, 123);
        assert_eq!(file.free_sectors(), 0);
    }
}

#[test]
fn preview_is_read_only_and_binds_exact_normalized_scope() {
    let temp = fixture();
    let root = temp.path();
    let plan = trim(root);
    let summary = plan.summary();
    assert_eq!(
        [
            summary.regions,
            summary.sidecars,
            summary.chunks,
            summary.records,
            summary.removed_chunks,
            summary.deletions
        ],
        [3, 6, 3, 7, 1, 3]
    );
    let removed = STORES
        .map(|store| record(store, REMOVE).len() as u64)
        .iter()
        .sum::<u64>();
    assert_eq!(summary.reclaimed_bytes(), 6 * 4096 + removed);
    let preview = |positions: &[ChunkPos]| Plan::trim(root, DIM, REMOVE.region(), positions);
    let both = preview(&[KEEP, REMOVE]).unwrap();
    assert_eq!(both.token(), preview(&[REMOVE, KEEP]).unwrap().token());
    assert_ne!(plan.token(), both.token());
    assert_ne!(
        plan.token(),
        Plan::compact(root, DIM, REMOVE.region()).unwrap().token()
    );
    for invalid in [
        vec![],
        vec![KEEP, KEEP],
        vec![PARTIAL],
        vec![ChunkPos::new(0, 0)],
        vec![ChunkPos::new(-9, 0)],
    ] {
        assert!(preview(&invalid).is_err());
    }
    assert!(!pending(root).unwrap());
    assert!(!root.join("session.lock").exists());
    assert!(!root.join(DIRECTORY).exists());
    for store in STORES {
        assert_eq!(
            fs::read_dir(root.join(DIM.directory()).join(store.directory()))
                .unwrap()
                .count(),
            3
        );
    }
}

#[test]
fn trim_replays_one_receipt_across_reopened_sessions() {
    let temp = fixture();
    let root = temp.path();
    let plan = trim(root);
    let mut session = Session::acquire(root).unwrap();
    let receipt = apply(&mut session, &plan);
    assert_eq!(receipt.operation, Operation::Trim);
    assert_eq!(receipt.removed[1], 1 << 31);
    assert_eq!(receipt.token, plan.token());
    assert!(pending(root).unwrap());
    assert!(matches!(
        Plan::compact(root, DIM, REMOVE.region()),
        Err(Error::Pending(_))
    ));
    verify_trim(&session);
    drop(session);
    let mut session = Session::acquire(root).unwrap();
    for _ in 0..2 {
        assert_eq!(
            recover(&mut session).unwrap(),
            Recovery::Committed(receipt.clone())
        );
    }
    let mut other = receipt.clone();
    other.id[7] ^= 1;
    assert!(matches!(
        other.acknowledge(&mut session),
        Err(Error::Approval)
    ));
    receipt.acknowledge(&mut session).unwrap();
    assert_eq!(recover(&mut session).unwrap(), Recovery::Clean);
    verify_trim(&session);
}

#[test]
fn compact_preserves_partial_and_external_payloads() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    for expected in [3 * 4096, 0] {
        let plan = Plan::compact(root, DIM, REMOVE.region()).unwrap();
        assert_eq!(plan.summary().reclaimed_bytes(), expected);
        let receipt = apply(&mut session, &plan);
        assert_eq!(receipt.operation, Operation::Compact);
        receipt.acknowledge(&mut session).unwrap();
        assert_eq!(session.slot(DIM, REMOVE).unwrap(), Status::Full);
        for store in STORES {
            for pos in [REMOVE, KEEP] {
                assert_eq!(
                    fs::read(sidecar(root, store, pos)).unwrap(),
                    record(store, pos)
                );
            }
        }
    }
}

#[test]
fn wrong_confirmation_and_cancel_leave_no_workspace() {
    let temp = fixture();
    let root = temp.path();
    let plan = trim(root);
    let mut session = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    assert!(matches!(
        plan.apply(&mut session, [0; 32], &stop),
        Err(Error::Approval)
    ));
    stop.cancel();
    assert!(matches!(
        plan.apply(&mut session, plan.token(), &stop),
        Err(Error::Cancelled)
    ));
    assert!(!root.join(DIRECTORY).exists());
    assert_eq!(plan, trim(root));
}

#[test]
fn stale_preview_detects_same_bytes_replaced_and_same_length_edits() {
    let temp = fixture();
    let root = temp.path();
    let plan = trim(root);
    let mut session = Session::acquire(root).unwrap();
    let path = sidecar(root, Store::Poi, KEEP);
    let original = root.join("detached");
    fs::rename(&path, &original).unwrap();
    fs::copy(&original, &path).unwrap();
    let stale = |session: &mut Session| plan.apply(session, plan.token(), &Cancellation::default());
    assert!(matches!(stale(&mut session), Err(Error::Changed(_))));
    fs::rename(&original, &path).unwrap();
    assert_eq!(trim(root), plan);
    let path = region(root, Store::Entities);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(matches!(stale(&mut session), Err(Error::Changed(_))));
    assert!(!pending(root).unwrap());
}

#[test]
fn stale_and_hardlinked_files_or_independent_scratch_prevent_approval() {
    let temp = fixture();
    let root = temp.path();
    let stale = sidecar(root, Store::Terrain, PARTIAL);
    fs::write(&stale, b"unreferenced").unwrap();
    assert!(Plan::compact(root, DIM, REMOVE.region()).is_err());
    fs::remove_file(&stale).unwrap();
    fs::hard_link(region(root, Store::Entities), &stale).unwrap();
    assert!(Plan::compact(root, DIM, REMOVE.region()).is_err());
    fs::remove_file(&stale).unwrap();
    let workspace = region(root, Store::Terrain).with_file_name(".r.-1.0.mca.crabgen");
    fs::create_dir(&workspace).unwrap();
    let foreign = workspace.join("undo");
    fs::write(&foreign, b"independent work").unwrap();
    assert!(matches!(
        Plan::compact(root, DIM, REMOVE.region()),
        Err(Error::Pending(_))
    ));
    assert_eq!(fs::read(&foreign).unwrap(), b"independent work");
}

fn interrupted(session: &mut Session) -> Plan {
    let plan = trim(session.root());
    FAIL_AT.set(Some(super::disk::COMMITTED));
    let result = plan.apply(session, plan.token(), &Cancellation::default());
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
    assert_eq!(FAIL_AT.get(), None);
    verify_trim(session);
    plan
}

#[test]
fn all_publications_without_commit_restore_the_exact_original_files() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let plan = interrupted(&mut session);
    drop(session);
    let mut session = Session::acquire(root).unwrap();
    assert_eq!(recover(&mut session).unwrap(), Recovery::Restored);
    assert_eq!(trim(root), plan);
    assert_eq!(recover(&mut session).unwrap(), Recovery::Clean);
}

#[test]
fn missing_backup_aborts_before_any_rollback() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let plan = interrupted(&mut session);
    let backup = plan
        .before
        .keys()
        .last()
        .unwrap()
        .backup(&root.join(DIRECTORY));
    let moved = root.join("temporarily-unavailable");
    fs::rename(&backup, &moved).unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Changed(_))));
    verify_trim(&session);
    fs::rename(&moved, &backup).unwrap();
    assert_eq!(recover(&mut session).unwrap(), Recovery::Restored);
    assert_eq!(trim(root), plan);
}

#[test]
fn committed_marker_and_live_conflicts_block_cleanup() {
    let temp = fixture();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let receipt = apply(&mut session, &trim(root));
    let dir = root.join(DIRECTORY);
    let foreign = dir.join("notes.txt");
    fs::write(&foreign, b"foreign").unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Invalid(_))));
    assert_eq!(fs::read(&foreign).unwrap(), b"foreign");
    fs::remove_file(&foreign).unwrap();
    let marker = dir.join(super::disk::COMMITTED);
    let bytes = fs::read(&marker).unwrap();
    fs::write(&marker, &bytes[..bytes.len() - 1]).unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Invalid(_))));
    fs::write(&marker, bytes).unwrap();
    let sidecar = sidecar(root, Store::Poi, KEEP);
    let previous = fs::read(&sidecar).unwrap();
    fs::write(&sidecar, b"changed by someone else").unwrap();
    assert!(matches!(
        receipt.acknowledge(&mut session),
        Err(Error::Changed(_))
    ));
    assert!(matches!(recover(&mut session), Err(Error::Changed(_))));
    assert_eq!(fs::read(&sidecar).unwrap(), b"changed by someone else");
    fs::write(&sidecar, previous).unwrap();
    receipt.acknowledge(&mut session).unwrap();
}

fn retry_recovery(session: &mut Session, plan: &Plan) {
    assert!(matches!(
        recover(session).unwrap(),
        Recovery::Clean | Recovery::Discarded | Recovery::Restored
    ));
    assert_eq!(trim(session.root()), *plan);
    assert_eq!(recover(session).unwrap(), Recovery::Clean);
}

#[test]
#[ignore = "exhaustive synchronous filesystem faults"]
fn interrupt_publication_and_checkpoint_cleanup_at_every_boundary() {
    for step in 0..100 {
        let temp = fixture();
        let mut session = Session::acquire(temp.path()).unwrap();
        let plan = trim(temp.path());
        FAIL.set(Some(step));
        let result = plan
            .apply(&mut session, plan.token(), &Cancellation::default())
            .and_then(|receipt| receipt.acknowledge(&mut session));
        let remaining = FAIL.replace(None);
        drop(session);
        let mut session = Session::acquire(temp.path()).unwrap();
        if remaining.is_some() {
            result.unwrap();
            assert!(step >= 25);
            verify_trim(&session);
            assert_eq!(recover(&mut session).unwrap(), Recovery::Clean);
            eprintln!("Verified {step} publication and checkpoint boundaries");
            return;
        }
        assert!(
            matches!(result, Err(Error::Io { .. })),
            "fault {step}: {result:?}"
        );
        match recover(&mut session).unwrap() {
            Recovery::Committed(receipt) => {
                verify_trim(&session);
                assert_eq!(receipt.token, plan.token());
                receipt.acknowledge(&mut session).unwrap();
            }
            Recovery::Clean if session.slot(DIM, REMOVE).unwrap() == Status::Absent => {
                // Directory sync can fail after removing a checkpointed marker.
                verify_trim(&session);
            }
            Recovery::Clean | Recovery::Discarded | Recovery::Restored => {
                assert_eq!(trim(temp.path()), plan);
            }
        }
        assert_eq!(recover(&mut session).unwrap(), Recovery::Clean);
    }
    panic!("publication fault range exhausted");
}

#[test]
#[ignore = "exhaustive synchronous filesystem faults"]
fn interrupt_restore_at_every_boundary() {
    for step in 0..100 {
        let temp = fixture();
        let mut session = Session::acquire(temp.path()).unwrap();
        let plan = interrupted(&mut session);
        FAIL.set(Some(step));
        let result = recover(&mut session);
        let remaining = FAIL.replace(None);
        drop(session);
        let mut session = Session::acquire(temp.path()).unwrap();
        retry_recovery(&mut session, &plan);
        if remaining.is_some() {
            assert_eq!(result.unwrap(), Recovery::Restored);
            assert!(step >= 10);
            eprintln!("Verified {step} rollback boundaries");
            return;
        }
        assert!(
            matches!(result, Err(Error::Io { .. })),
            "fault {step}: {result:?}"
        );
    }
    panic!("rollback fault range exhausted");
}
