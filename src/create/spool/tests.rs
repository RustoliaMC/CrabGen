use super::{Error, at};
use std::{cell::Cell, io, path::Path};
thread_local! {
    static FAIL:Cell<Option<usize>>=const{Cell::new(None)};
}
pub(super) fn boundary(path: &Path) -> Result<(), Error> {
    if let Some(n) = FAIL.get() {
        FAIL.set(n.checked_sub(1));
        if n == 0 {
            return Err(at(path)(io::Error::other("injected spool failure")));
        }
    }
    Ok(())
}

use super::{Cancellation, ChunkPos, Dimension, Hash, Record, RegionPos, Spool};
use crate::profile::JAVA_26_4;
use crabgen_anvil::{Limits, Region};
use crabgen_nbt::{Compound, Document, Tag, TagType, decode, encode};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
};
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const INPUT: Hash = [99; 32];

fn bytes(mut root: Compound) -> Vec<u8> {
    root.insert("DataVersion".into(), Tag::Int(5136));
    encode(
        &Document {
            name: String::new(),
            root,
        },
        crabgen_nbt::Limits::default(),
    )
    .unwrap()
}

fn record_for([x, z]: [i32; 2], dimension: Dimension, status: &str) -> Record {
    let palette = |name: &str| {
        Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(TagType::String, vec![Tag::String(name.into())]),
        )]))
    };
    let range = JAVA_26_4.sections(dimension);
    let low = range.start;
    let sections = range
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), palette("minecraft:air")),
                ("biomes".into(), palette("minecraft:plains")),
            ]))
        })
        .collect();
    let terrain = bytes(Compound::from([
        ("xPos".into(), Tag::Int(x)),
        ("zPos".into(), Tag::Int(z)),
        ("yPos".into(), Tag::Int(i32::from(low))),
        ("status".into(), Tag::String(format!("minecraft:{status}"))),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ]));
    let entities = (x % 2 == 0).then(|| {
        bytes(Compound::from([
            ("Position".into(), Tag::IntArray(vec![x, z])),
            ("Entities".into(), Tag::List(TagType::Compound, vec![])),
        ]))
    });
    let points = (z % 2 == 0).then(|| {
        bytes(Compound::from([(
            "Sections".into(),
            Tag::Compound(Compound::new()),
        )]))
    });
    Record {
        position: [x, z],
        terrain,
        entities,
        points,
        carts: 0,
        guardians: 0,
        residents: 0,
        creatures: 0,
    }
}

fn input(position: [i32; 2]) -> Record {
    record_for(position, DIM, "full")
}

fn spool() -> (TempDir, PathBuf, Spool) {
    let temp = tempdir().unwrap();
    let path = temp.path().join("spool");
    let spool = Spool::create(&path, DIM, INPUT).unwrap();
    (temp, path, spool)
}

fn coverage(spool: &Spool) -> Vec<(RegionPos, [u32; 32])> {
    spool
        .index
        .keys()
        .map(|&[x, z]| {
            let region = RegionPos::new(x, z).unwrap();
            (region, spool.rows(region))
        })
        .collect()
}

#[test]
fn reproducible_prefix_across_batches_and_deterministic_sorted_groups() {
    let stop = &Cancellation::default();
    let (temp, path, mut a) = spool();
    let records = [[-1, 31], [0, 2], [-31, 0], [-4, 2], [0, 0], [-45, -1]].map(input);
    a.append(&records[..2], stop).unwrap();
    let pin = a.prefix();
    let mut replay = super::Prefix::new(DIM, INPUT);
    assert!(replay.is_empty());
    replay.extend(&records[..1]).unwrap();
    replay.extend(&records[1..2]).unwrap();
    assert_eq!(replay.digest(), pin);
    assert_eq!(replay.len(), a.len());
    drop(a);
    let mut a = Spool::open(&path, DIM, INPUT).unwrap();
    assert_eq!(a.prefix(), pin);
    assert_eq!(a.len(), 2);
    assert!(a.contains(ChunkPos::new(-1, 31)));
    assert!(!a.contains(ChunkPos::new(-31, 0)));
    a.append(&records[2..], stop).unwrap();
    let mut b = Spool::create(&temp.path().join("b"), DIM, INPUT).unwrap();
    b.append(&records, stop).unwrap();
    assert_eq!(a.prefix(), b.prefix());
    replay.extend(&records[2..]).unwrap();
    assert_eq!(replay.digest(), b.prefix());
    assert_eq!(replay.len(), b.len());
    let mut c = Spool::create(&temp.path().join("c"), DIM, INPUT).unwrap();
    for record in records.iter().rev() {
        c.append(std::slice::from_ref(record), stop).unwrap();
    }
    assert_ne!(a.prefix(), c.prefix());
    let baseline = a.finish(coverage(&a), stop).unwrap();
    let reversed = c.finish(coverage(&c), stop).unwrap();
    assert_eq!(baseline.regions, reversed.regions);
    assert_eq!(baseline.regions.len(), 7);
    assert_eq!(baseline.sidecars, [] as [PathBuf; 0]);
    for name in &baseline.regions {
        assert_eq!(
            fs::read(baseline.root.join(name)).unwrap(),
            fs::read(reversed.root.join(name)).unwrap()
        );
        let file = Region::open(baseline.root.join(name)).unwrap();
        let mut next = 2;
        for entry in file.entries() {
            assert_eq!(entry.offset, next);
            assert_eq!(entry.timestamp, 0);
            next += u32::from(entry.sectors);
        }
    }
    baseline.verify(stop).unwrap();
    a.append(&[input([0, 10])], stop).unwrap();
    drop(a);
    let resumed = Spool::open(&path, DIM, INPUT).unwrap();
    assert_eq!(resumed.len(), 7);
}

#[test]
fn all_supported_stages_in_each_dimension() {
    let temp = tempdir().unwrap();
    let stop = &Cancellation::default();
    for dimension in [DIM, Dimension::Nether, Dimension::End] {
        let path = temp.path().join(dimension.to_string());
        let mut spool = Spool::create(&path, dimension, INPUT).unwrap();
        let records = [
            "structure_starts",
            "noise_biomes",
            "terrain",
            "initialize_light",
            "full",
        ]
        .into_iter()
        .zip(1_i32..)
        .map(|(status, x)| record_for([x, 1], dimension, status))
        .collect::<Vec<_>>();
        spool.append(&records, stop).unwrap();
        let output = spool.finish(coverage(&spool), stop).unwrap();
        let terrain = output
            .root
            .join(dimension.directory())
            .join("region/r.0.0.mca");
        let mut file = Region::open(terrain).unwrap();
        for record in records {
            assert_eq!(
                file.read(ChunkPos::new(record.position[0], 1), Limits::default())
                    .unwrap(),
                Some(record.terrain)
            );
        }
    }
}

#[test]
fn masks_are_exhaustive_and_nonempty_and_no_validation_error_changes_the_prefix() {
    let (_temp, path, mut spool) = spool();
    let stop = &Cancellation::default();
    assert!(matches!(spool.append(&[], stop), Err(Error::Limit(_))));
    assert!(spool.finish([], stop).is_err());
    assert!(matches!(
        spool.append(&[input([1, 1]), input([1, 1])], stop),
        Err(Error::Duplicate(_))
    ));
    let mut invalid = input([1, 1]);
    invalid.position[0] = 2;
    assert!(matches!(
        spool.append(&[invalid], stop),
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        spool.append(&[record_for([1, 1], DIM, "features")], stop),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        spool.append(&[input([i32::MAX, i32::MAX])], stop),
        Err(Error::Invalid(_))
    ));
    assert!(spool.is_empty());
    spool
        .append(&[input([-1, 0]), input([-32, 1]), input([0, 0])], stop)
        .unwrap();
    let pin = spool.prefix();
    assert!(matches!(
        spool.append(&[input([3, 1]), input([-1, 0])], stop),
        Err(Error::Duplicate(_))
    ));
    let [left, right]: [_; 2] = coverage(&spool).try_into().unwrap();
    assert_eq!(left.1[0], 1 << 31);
    assert_eq!(left.1[1], 1);
    let extra = (RegionPos::new(2, 2).unwrap(), [0; 32]);
    let mut wrong = left;
    wrong.1[0] = 1;
    for rows in [
        vec![left],
        vec![left, right, right],
        vec![left, right, extra],
        vec![wrong, right],
    ] {
        assert!(matches!(spool.finish(rows, stop), Err(Error::Coverage)));
    }
    assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    assert_eq!(spool.prefix(), pin);
    spool.finish([right, left], stop).unwrap();
}

#[test]
fn abandoned_tail_recovery_requires_matching_prefix_and_inputs() {
    let (_temp, path, mut spool) = spool();
    let stop = &Cancellation::default();
    spool.append(&[input([-1, 0])], stop).unwrap();
    assert!(Spool::create(&path, DIM, INPUT).is_err());
    assert!(matches!(
        Spool::open(&path, DIM, INPUT),
        Err(Error::Busy(_))
    ));
    let prefix = spool.prefix();
    drop(spool);
    let records = path.join("records");
    let original = fs::read(&records).unwrap();
    let extra = path.join("draft-preserve");
    fs::write(&extra, b"private").unwrap();
    OpenOptions::new()
        .append(true)
        .open(&records)
        .unwrap()
        .write_all(b"uncommitted suffix")
        .unwrap();
    let tail = fs::read(&records).unwrap();
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(matches!(
        Spool::open_with(&path, DIM, INPUT, &cancelled),
        Err(Error::Cancelled)
    ));
    assert!(Spool::open(&path, Dimension::Nether, INPUT).is_err());
    assert!(Spool::open(&path, DIM, [1; 32]).is_err());
    assert_eq!(fs::read(&records).unwrap(), tail);
    assert_eq!(Spool::open(&path, DIM, INPUT).unwrap().prefix(), prefix);
    assert_eq!(fs::read(&records).unwrap(), original);
    assert_eq!(fs::read(extra).unwrap(), b"private");
}

#[test]
fn damaged_committed_frame_or_marker_is_never_treated_as_a_recoverable_tail() {
    let (_temp, path, mut spool) = spool();
    spool
        .append(&[input([-1, 0]), input([0, 0])], &Cancellation::default())
        .unwrap();
    drop(spool);
    for name in ["records", "checkpoint"] {
        let file = path.join(name);
        let bytes = fs::read(&file).unwrap();
        let mut changes = vec![bytes[..bytes.len() - 1].to_vec()];
        for i in [0, 16, 80, bytes.len() - 1] {
            let mut corrupt = bytes.clone();
            corrupt[i] ^= 0xff;
            corrupt.extend_from_slice(b"unknown suffix");
            changes.push(corrupt);
        }
        for corrupt in changes {
            fs::write(&file, &corrupt).unwrap();
            assert!(Spool::open(&path, DIM, INPUT).is_err());
            assert_eq!(fs::read(&file).unwrap(), corrupt);
        }
        fs::write(&file, &bytes).unwrap();
        assert_eq!(Spool::open(&path, DIM, INPUT).unwrap().len(), 2);
    }
}

#[test]
fn aliases_and_replaced_byte_identical_files_rejected_without_modification() {
    let (temp, path, mut spool) = spool();
    let stop = &Cancellation::default();
    spool.append(&[input([0, 0])], stop).unwrap();
    let alias = temp.path().join("alias");
    fs::hard_link(path.join("records"), &alias).unwrap();
    assert!(spool.append(&[input([1, 0])], stop).is_err());
    drop(spool);
    assert!(Spool::open(&path, DIM, INPUT).is_err());
    fs::remove_file(alias).unwrap();
    for name in ["records", "checkpoint"] {
        let file = path.join(name);
        let old = path.join("old");
        fs::rename(&file, &old).unwrap();
        fs::copy(&old, &file).unwrap();
        assert!(Spool::open(&path, DIM, INPUT).is_err());
        assert_eq!(fs::read(&file).unwrap(), fs::read(&old).unwrap());
        fs::remove_file(&file).unwrap();
        fs::rename(&old, &file).unwrap();
    }
    let moved = temp.path().join("relocated");
    fs::rename(&path, &moved).unwrap();
    assert!(Spool::open(&moved, DIM, INPUT).is_err());
}

#[test]
fn every_append_boundary_recovers_only_the_old_or_new_complete_batch() {
    let stop = &Cancellation::default();
    let mut committed = 0;
    for step in 0..25 {
        let (_temp, path, mut spool) = spool();
        spool.append(&[input([-1, 0])], stop).unwrap();
        let old = spool.prefix();
        FAIL.set(Some(step));
        let result = spool.append(&[input([0, 0]), input([1, 1])], stop);
        FAIL.set(None);
        if result.is_ok() {
            assert_eq!(committed, 1);
            assert_eq!(step, 12);
            return;
        }
        assert!(matches!(
            spool.finish(coverage(&spool), stop),
            Err(Error::Reopen)
        ));
        drop(spool);
        let mut resumed = Spool::open(&path, DIM, INPUT).unwrap();
        if resumed.len() == 1 {
            assert_eq!(resumed.prefix(), old);
            resumed
                .append(&[input([0, 0]), input([1, 1])], stop)
                .unwrap();
        } else {
            committed += 1;
        }
        assert_eq!(resumed.len(), 3);
        assert!(resumed.contains(ChunkPos::new(0, 0)));
        assert!(resumed.contains(ChunkPos::new(1, 1)));
        resumed
            .finish(coverage(&resumed), stop)
            .unwrap()
            .verify(stop)
            .unwrap();
    }
    panic!("append never finished");
}

#[test]
fn large_external_payload_and_interrupted_pack_retry_preserve_private_inventory() {
    let (_temp, _path, mut spool) = spool();
    let stop = &Cancellation::default();
    let mut data = input([-1, -1]);
    let mut doc = decode(&data.terrain, crabgen_nbt::Limits::default()).unwrap();
    let mut state = 0x4ac1_475a_4876_451d_u64;
    let mut opaque = Vec::with_capacity(1_100_000);
    for _ in 0..137_500 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        opaque.extend_from_slice(&state.to_le_bytes());
    }
    doc.root.insert("opaque".into(), Tag::ByteArray(opaque));
    data.terrain = bytes(doc.root);
    spool.append(std::slice::from_ref(&data), stop).unwrap();
    FAIL.set(Some(0));
    let result = spool.finish(coverage(&spool), stop);
    FAIL.set(None);
    assert!(result.is_err());
    let mut output = spool.finish(coverage(&spool), stop).unwrap();
    output.verify(stop).unwrap();
    assert_eq!(output.sidecars.len(), 1);
    assert_eq!(output.regions.len(), 1);
    assert!(output.sidecars[0].ends_with("c.-1.-1.mcc"));
    let mut region = Region::open(output.root.join(&output.regions[0])).unwrap();
    assert_eq!(
        region
            .read(ChunkPos::new(-1, -1), Limits::default())
            .unwrap(),
        Some(data.terrain)
    );
    output.regions.push(PathBuf::from("../outside"));
    assert!(output.verify(stop).is_err());
    output.regions.pop();
    let file = output.root.join(&output.sidecars[0]);
    fs::write(file, b"modified").unwrap();
    assert!(output.verify(stop).is_err());
}

#[test]
fn size_and_cancellation_guards_do_not_start_a_write() {
    let (_temp, path, mut spool) = spool();
    let stop = &Cancellation::default();
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(matches!(
        spool.append(&[input([1, 0])], &cancelled),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        spool.finish([], &cancelled),
        Err(Error::Cancelled)
    ));
    let mut records = (0..=super::MAX_BATCH)
        .map(|_| input([0, 0]))
        .collect::<Vec<_>>();
    assert!(matches!(spool.append(&records, stop), Err(Error::Limit(_))));
    records.truncate(1);
    for x in 0..super::MAX_REGIONS {
        spool
            .index
            .insert([i32::try_from(x).unwrap(), 1], super::Head::default());
    }
    assert!(matches!(spool.append(&records, stop), Err(Error::Limit(_))));
    assert_eq!(fs::metadata(path.join("records")).unwrap().len(), 0);
}

#[test]
fn exact_full_region_batch_and_fresh_file_identities() {
    let (_temp, path, mut spool) = spool();
    let stop = &Cancellation::default();
    let records = (0..1024)
        .rev()
        .map(|slot| input([slot % 32 - 32, slot / 32]))
        .collect::<Vec<_>>();
    spool.append(&records, stop).unwrap();
    let pin = spool.prefix();
    drop(records);
    drop(spool);
    let mut resumed = Spool::open(&path, DIM, INPUT).unwrap();
    let region = RegionPos::new(-1, 0).unwrap();
    assert_eq!(resumed.len(), 1024);
    assert_eq!(resumed.prefix(), pin);
    assert_eq!(resumed.rows(region), [u32::MAX; 32]);
    let output = resumed.finish([(region, [u32::MAX; 32])], stop).unwrap();
    assert_eq!(output.regions.len(), 3);
    let terrain = output.root.join(&output.regions[0]);
    assert_eq!(Region::open(&terrain).unwrap().entries().count(), 1024);
    output.verify(stop).unwrap();
    let old = output.root.join("original");
    fs::rename(&terrain, &old).unwrap();
    fs::copy(old, terrain).unwrap();
    assert!(output.verify(stop).is_err());
}

#[test]
fn disk_free_replay_pins_all_store_bytes_and_job_inputs() {
    let original = input([0, 0]);
    let mut replay = super::Prefix::new(DIM, INPUT);
    replay.extend(std::slice::from_ref(&original)).unwrap();
    let mut changed = input([0, 0]);
    let digest = |dimension, job, record: &Record| {
        let mut pin = super::Prefix::new(dimension, job);
        pin.extend(std::slice::from_ref(record)).unwrap();
        pin.digest()
    };
    let pin = replay.digest();
    assert_ne!(pin, digest(Dimension::End, INPUT, &original));
    assert_ne!(pin, digest(DIM, [0; 32], &original));
    changed.carts = 3;
    assert_eq!(pin, digest(DIM, INPUT, &changed));
    changed.entities = None;
    assert_ne!(pin, digest(DIM, INPUT, &changed));
    let mut changed = input([0, 0]);
    changed.terrain.push(1);
    assert_ne!(pin, digest(DIM, INPUT, &changed));
    changed.terrain.pop();
    changed.points = None;
    assert_ne!(pin, digest(DIM, INPUT, &changed));
    let mut changed = input([0, 0]);
    changed.position[1] += 1;
    assert_ne!(pin, digest(DIM, INPUT, &changed));
}
