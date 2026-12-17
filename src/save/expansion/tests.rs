//! Only isolated synthetic saves may be mutated.
use super::{Error, io_error};
use std::{cell::Cell, io, path::Path};
thread_local! {
    static FAIL:Cell<Option<usize>>=const{Cell::new(None)};
}

pub(super) fn boundary(path: &Path) -> Result<(), Error> {
    if let Some(index) = FAIL.get() {
        FAIL.set(index.checked_sub(1));
        if index == 0 {
            return Err(io_error(path)(io::Error::other(
                "interrupted expansion checkpoint",
            )));
        }
    }
    Ok(())
}

use super::{
    Cancellation, Dimension, Plan, Progress, Session, append, journal, maintenance, pending,
    recover,
};
use crate::{
    decorated::Record,
    profile::WorldSettings,
    save::{GENERATION, LEVEL, fresh, session::Status},
};
use crabgen_anvil::ChunkPos;
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::fs;
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const INPUT: [u8; 32] = [17; 32];
const WORK: &str = ".crabgen-expansion";
const FULL: &str = "minecraft:full";
const EARLY: &str = "minecraft:structure_starts";
const NOISE: &str = "minecraft:noise_biomes";

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let data = fresh::metadata(WorldSettings::normal(42), "Expansion fixture", [0, 70, 0]).unwrap();
    fs::create_dir_all(root.join("data/minecraft")).unwrap();
    for (name, document) in [(LEVEL, data.level), (GENERATION, data.generation)] {
        fs::write(
            root.join(name),
            encode_gzip(&document, Limits::default()).unwrap(),
        )
        .unwrap();
    }
    temp
}

fn nbt(mut root: Compound) -> Vec<u8> {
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

fn pos(x: i32) -> ChunkPos {
    ChunkPos::new(x, 0)
}

fn record(x: i32, status: &str) -> Record {
    let palette = |name: &str| {
        Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(TagType::String, vec![Tag::String(name.into())]),
        )]))
    };
    let sections = (-4..20)
        .map(|y| {
            let mut section = Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), palette("minecraft:air")),
                ("biomes".into(), palette("minecraft:plains")),
            ]);
            if status == NOISE {
                section.insert("noise_biomes".into(), palette("minecraft:plains"));
            }
            Tag::Compound(section)
        })
        .collect();
    let terrain = nbt(Compound::from([
        ("xPos".into(), Tag::Int(x)),
        ("zPos".into(), Tag::Int(0)),
        ("yPos".into(), Tag::Int(-4)),
        ("status".into(), Tag::String(status.into())),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ]));
    let entities = (x == 32).then(|| {
        nbt(Compound::from([
            ("Position".into(), Tag::IntArray(vec![x, 0])),
            ("Entities".into(), Tag::List(TagType::Compound, vec![])),
        ]))
    });
    let points = (x == 32).then(|| {
        nbt(Compound::from([(
            "Sections".into(),
            Tag::Compound(Compound::new()),
        )]))
    });
    Record {
        position: [x, 0],
        terrain,
        entities,
        points,
        carts: 0,
        guardians: 0,
        residents: 0,
        creatures: 0,
    }
}

fn group<'a>(session: &Session, record: &'a Record) -> append::Plan<'a> {
    append::Plan::new(session, DIM, [record], 123, &Cancellation::default()).unwrap()
}

fn plan<'a>(session: &Session, records: impl IntoIterator<Item = &'a Record>) -> Plan<'a> {
    Plan::new(
        session,
        DIM,
        INPUT,
        records.into_iter().map(|r| group(session, r)),
        &Cancellation::default(),
    )
    .unwrap()
}

fn run(session: &mut Session, plan: &Plan<'_>) -> Progress {
    plan.apply(session, plan.token(), &Cancellation::default(), |_| {})
        .unwrap()
}

#[test]
fn ordered_groups_initialize_missing_stores_and_repeat_as_skips() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let records = [record(0, EARLY), record(-1, FULL), record(32, FULL)];
    let preview = plan(&session, &records);
    assert_eq!(preview.summary().inserted, 3);
    assert_ne!(
        preview.token(),
        plan(&session, records.iter().rev()).token()
    );
    assert!(!root.join("dimensions").exists());
    let mut seen = Vec::new();
    let result = preview
        .apply(
            &mut session,
            preview.token(),
            &Cancellation::default(),
            |p| {
                let last = p.last.as_ref().unwrap();
                seen.push(last.region.x());
                assert_eq!(
                    last.appended.as_deref(),
                    Some(preview.groups()[seen.len() - 1].masks())
                );
            },
        )
        .unwrap();
    assert_eq!(seen, [0, -1, 1]);
    assert_eq!([result.completed, result.total, result.inserted], [3, 3, 3]);
    assert_eq!(result.input, INPUT);
    assert_eq!(
        session.slot(DIM, pos(0)).unwrap(),
        Status::Partial(EARLY.into())
    );
    assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Full);
    let skipped = plan(&session, &records);
    let result = run(&mut session, &skipped);
    assert_eq!(
        [
            result.completed,
            result.inserted,
            result.skipped_full,
            result.unchanged_partial
        ],
        [3, 0, 2, 1]
    );
    assert_eq!(result.last, None);
    assert!(!pending(root).unwrap());
    assert_eq!(
        fs::read_dir(root.join(WORK).join("history"))
            .unwrap()
            .count(),
        3
    );
}

#[test]
fn verified_early_promotions_and_target_masks_remain_separate() {
    let temp = world();
    let mut session = Session::acquire(temp.path()).unwrap();
    let early = record(1, EARLY);
    let noise = record(1, NOISE);
    let requested = record(0, FULL);
    let stop = Cancellation::default();
    let first = plan(&session, [&early]);
    assert_eq!(run(&mut session, &first).inserted, 1);
    let group =
        append::Plan::with_baselines(&session, DIM, [&requested, &noise], [&early], 4, &stop)
            .unwrap();
    let plan = Plan::new(&session, DIM, INPUT, [group], &stop).unwrap();
    let mut rows = [0; 32];
    rows[0] = 1;
    let subset = plan.groups()[0].masks().within(&rows);
    assert_eq!([subset.inserted, subset.promoted], [1, 0]);
    let progress = run(&mut session, &plan);
    assert_eq!([progress.inserted, progress.promoted], [1, 1]);
    assert_eq!(
        session.slot(DIM, pos(1)).unwrap(),
        Status::Partial(NOISE.into())
    );
    let terrain = record(1, "minecraft:terrain");
    let next = append::Plan::with_baselines(&session, DIM, [&terrain], [&noise], 5, &stop).unwrap();
    let plan = Plan::new(&session, DIM, INPUT, [next], &stop).unwrap();
    assert_eq!(run(&mut session, &plan).promoted, 1);
}

#[test]
fn input_identity_wrong_dimension_and_duplicates_fail_before_writing() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let one = record(-1, FULL);
    let stop = Cancellation::default();
    let new = || group(&session, &one);
    assert!(matches!(
        Plan::new(&session, DIM, INPUT, [], &stop),
        Err(Error::Empty)
    ));
    assert!(matches!(
        Plan::new(&session, DIM, INPUT, [new(), new()], &stop),
        Err(Error::Region(_))
    ));
    assert!(matches!(
        Plan::new(&session, Dimension::End, INPUT, [new()], &stop),
        Err(Error::Region(_))
    ));
    let correct = Plan::new(&session, DIM, INPUT, [new()], &stop).unwrap();
    let stale = Plan::new(&session, DIM, [0; 32], [new()], &stop).unwrap();
    assert!(matches!(
        correct.apply(&mut session, stale.token(), &stop, |_| {}),
        Err(Error::Approval)
    ));
    assert!(!root.join("dimensions").exists());
    assert!(!root.join(WORK).exists());
}

#[test]
fn changed_last_group_blocks_all_writes_before_admission() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let records = [record(0, FULL), record(-1, FULL)];
    let existing = plan(&session, [&records[1]]);
    run(&mut session, &existing);
    let preview = plan(&session, &records);
    let old = root.join(DIM.directory()).join("region/r.-1.0.mca");
    let detached = root.join("detached");
    fs::rename(&old, &detached).unwrap();
    fs::copy(&detached, &old).unwrap();
    assert!(matches!(
        preview.apply(
            &mut session,
            preview.token(),
            &Cancellation::default(),
            |_| {}
        ),
        Err(Error::Journal(journal::Error::Changed(_)))
    ));
    assert_eq!(session.slot(DIM, pos(0)).unwrap(), Status::Absent);
    assert!(!pending(root).unwrap());
}

#[test]
fn cancel_after_one_checkpoint_leaves_the_remaining_region_absent() {
    let temp = world();
    let mut session = Session::acquire(temp.path()).unwrap();
    let records = [record(0, FULL), record(32, FULL)];
    let plan = plan(&session, &records);
    let stop = Cancellation::default();
    let progress = plan
        .apply(&mut session, plan.token(), &stop, |_| stop.cancel())
        .unwrap();
    assert_eq!([progress.completed, progress.total], [1, 2]);
    assert_eq!(session.slot(DIM, pos(0)).unwrap(), Status::Full);
    assert_eq!(session.slot(DIM, pos(32)).unwrap(), Status::Absent);
    assert_eq!(recover(&mut session).unwrap(), None);
}

#[test]
fn pending_expansion_cannot_be_consumed_as_maintenance_or_standalone_work() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let records = [record(-1, FULL), record(0, FULL)];
    let preview = plan(&session, &records);
    FAIL.set(Some(1));
    assert!(matches!(
        preview.apply(
            &mut session,
            preview.token(),
            &Cancellation::default(),
            |_| {}
        ),
        Err(Error::Io { .. })
    ));
    assert!(pending(root).unwrap());
    assert!(matches!(
        journal::recover(&mut session),
        Err(journal::Error::Pending(_))
    ));
    assert!(matches!(
        maintenance::recover(&mut session),
        Err(maintenance::Error::Unowned(_))
    ));
    assert!(matches!(
        journal::Plan::compact(root, DIM, pos(-1).region()),
        Err(journal::Error::Pending(_))
    ));
    assert!(matches!(
        append::Plan::new(&session, DIM, [&records[1]], 0, &Cancellation::default()),
        Err(journal::Error::Pending(_))
    ));
    assert_eq!(recover(&mut session).unwrap().unwrap().completed, 1);
    assert_eq!(session.slot(DIM, pos(0)).unwrap(), Status::Absent);
}

#[test]
fn unowned_standalone_and_maintenance_markers_remain_untouched() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let data = record(-1, FULL);
    let receipt = group(&session, &data)
        .apply(&mut session, &Cancellation::default())
        .unwrap()
        .unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Conflict(_))));
    assert_eq!(
        journal::recover(&mut session).unwrap(),
        journal::Recovery::Committed(receipt.clone())
    );
    receipt.acknowledge(&mut session).unwrap();
    let folder = root.join(".crabgen-maintenance");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("active"), b"not this operation").unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Conflict(_))));
    assert_eq!(
        fs::read(folder.join("active")).unwrap(),
        b"not this operation"
    );
}

#[test]
fn same_plan_with_different_transaction_id_is_never_acknowledged() {
    use super::{
        disk,
        record::{State, Ticket},
    };
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let data = record(-1, FULL);
    let preview = plan(&session, [&data]);
    let group = &preview.groups()[0];
    let receipt = group
        .apply(&mut session, &Cancellation::default())
        .unwrap()
        .unwrap();
    let mut ticket = Ticket::new(group).unwrap();
    ticket.id = receipt.id;
    ticket.id[0] ^= 1;
    let state = State {
        progress: Progress::new(&preview),
        ticket,
        world: journal::world_id(session.root(), DIM).unwrap(),
    };
    disk::initialize(&session).unwrap();
    disk::publish(&session, None, &state).unwrap();
    assert!(matches!(
        recover(&mut session),
        Err(Error::Journal(journal::Error::Pending(_)))
    ));
    assert!(journal::pending(root).unwrap());
    assert!(pending(root).unwrap());
}

#[test]
fn interrupted_checkpoints_replay_one_receipt_and_never_resume_the_suffix() {
    for boundary in 0..=7 {
        let temp = world();
        let root = temp.path();
        let mut session = Session::acquire(root).unwrap();
        let records = [record(-1, FULL), record(0, FULL), record(32, FULL)];
        let preview = plan(&session, &records);
        FAIL.set(Some(boundary));
        let result = preview.apply(
            &mut session,
            preview.token(),
            &Cancellation::default(),
            |_| {},
        );
        assert!(
            matches!(result, Err(Error::Io { .. })),
            "{boundary}: {result:?}"
        );
        assert_eq!(FAIL.get(), None);
        drop(session);
        let mut session = Session::acquire(root).unwrap();
        let progress = recover(&mut session).unwrap();
        let completed = match boundary {
            0 => 0,
            1..=4 => 1,
            _ => 2,
        };
        if completed == 0 {
            assert_eq!(progress, None);
        } else {
            let progress = progress.unwrap();
            assert_eq!(progress.input, INPUT);
            assert_eq!(progress.token, preview.token());
            assert_eq!(progress.completed, completed as u64);
            assert_eq!(progress.inserted, completed as u64);
            let last = progress.last.unwrap();
            assert_eq!(last.token, preview.groups()[completed - 1].token());
            assert_eq!(
                last.appended.as_deref(),
                Some(preview.groups()[completed - 1].masks())
            );
        }
        for (i, x) in [-1, 0, 32].into_iter().enumerate() {
            let expected = if i < completed {
                Status::Full
            } else {
                Status::Absent
            };
            assert_eq!(session.slot(DIM, pos(x)).unwrap(), expected);
        }
        assert_eq!(
            fs::read_dir(root.join(WORK).join("history"))
                .unwrap()
                .count(),
            completed
        );
        assert_eq!(recover(&mut session).unwrap(), None);
        assert!(!journal::pending(root).unwrap());
        assert!(!pending(root).unwrap());
    }
}

#[test]
fn damaged_history_prevents_acknowledgment() {
    let temp = world();
    let root = temp.path();
    let mut session = Session::acquire(root).unwrap();
    let data = record(0, FULL);
    let preview = plan(&session, [&data]);
    FAIL.set(Some(3));
    assert!(matches!(
        preview.apply(
            &mut session,
            preview.token(),
            &Cancellation::default(),
            |_| {}
        ),
        Err(Error::Io { .. })
    ));
    let path = fs::read_dir(root.join(WORK).join("history"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(matches!(recover(&mut session), Err(Error::Invalid(_))));
    assert!(journal::pending(root).unwrap());
    fs::write(&path, bytes).unwrap();
    assert_eq!(recover(&mut session).unwrap().unwrap().completed, 1);
}
