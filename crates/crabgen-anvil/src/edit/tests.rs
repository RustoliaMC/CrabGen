use super::*;
use crate::fsops::injection;
use std::fs::{self, File};
use tempfile::{TempDir, tempdir};

const POS: ChunkPos = ChunkPos::new(-1, -1);
const OTHER: ChunkPos = ChunkPos::new(-2, -1);

fn source() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(POS.region().file_name());
    let mut writer = RegionWriter::create(&path).unwrap();
    writer.write(POS, 91, Compression::Lz4, b"old").unwrap();
    writer
        .write(OTHER, 42, Compression::Gzip, b"retained")
        .unwrap();
    writer.finish().unwrap();
    (dir, path)
}

#[test]
fn compact_copy() {
    let (_dir, path) = source();
    let mut original = Region::open(&path).unwrap();
    let limits = Limits::default();
    let raw = original.read_raw(OTHER, limits).unwrap();
    drop(original);
    let (result, count) = injection::run(0, || RegionEdit::open(&path, limits).unwrap().commit());
    assert_eq!(result.unwrap().records, 2);
    assert!(count > 0);
    let mut actual = Region::open(&path).unwrap();
    assert_eq!(actual.read_raw(OTHER, limits).unwrap(), raw);
    assert_eq!(actual.entry(OTHER).unwrap().unwrap().timestamp, 42);
    assert!(fs::metadata(path).is_ok());
}

const ABSENT: ChunkPos = ChunkPos::new(-32, -32);
const SMALL: ChunkPos = ChunkPos::new(-32, -29);
const LARGE: usize = 255 * 4096 - 4;

#[test]
fn stage_is_private_advisory_lock_survives_publication_and_new_editors() {
    let (_dir, path) = source();
    let limits = Limits::default();
    let original = fs::read(&path).unwrap();
    let mut edit = RegionEdit::open(&path, limits).unwrap();
    assert_eq!(edit.source().pos(), POS.region());
    assert!(matches!(
        RegionEdit::open(&path, limits).unwrap_err().kind,
        ErrorKind::Busy
    ));
    assert!(matches!(
        RegionEdit::recover(&path).unwrap_err().kind,
        ErrorKind::Busy
    ));
    edit.write(POS, 7, Compression::Zlib, b"replacement")
        .unwrap();
    assert!(edit.delete(OTHER).unwrap());
    assert!(!edit.delete(ABSENT).unwrap());
    let prepared = edit.prepare().unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    let mut staged = Region::open(prepared.staged_path()).unwrap();
    assert_eq!(staged.read(POS, limits).unwrap().unwrap(), b"replacement");
    assert_eq!(staged.entry(OTHER).unwrap(), None);
    drop(staged);
    assert_eq!(prepared.report().writes, 1);
    assert_eq!(prepared.report().deletions, 1);
    assert!(matches!(
        RegionEdit::open(&path, limits).unwrap_err().kind,
        ErrorKind::Busy
    ));
    prepared.abort().unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    let edit = RegionEdit::open(&path, limits).unwrap();
    drop(edit);
    assert!(matches!(
        RegionEdit::open(&path, limits).unwrap_err().kind,
        ErrorKind::RecoveryRequired
    ));
    assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Discarded);
    assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Clean);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn batch_edits_and_compaction_retain_mixed_raw_codecs() {
    let dir = tempdir().unwrap();
    let region = POS.region();
    let path = dir.path().join(region.file_name());
    let codecs = [
        Compression::Gzip,
        Compression::Lz4,
        Compression::Zlib,
        Compression::None,
    ];
    let mut writer = RegionWriter::create(&path).unwrap();
    for slot in (0..SLOTS).rev() {
        writer
            .write(
                region.chunk(slot),
                u32::from(slot),
                codecs[usize::from(slot) % 4],
                &slot.to_le_bytes(),
            )
            .unwrap();
    }
    writer.finish().unwrap();
    let limits = Limits::default();
    let mut reader = Region::open(&path).unwrap();
    let originals: Vec<_> = (0..SLOTS)
        .map(|slot| {
            reader
                .read_raw(region.chunk(slot), limits)
                .unwrap()
                .unwrap()
        })
        .collect();
    drop(reader);
    let len = fs::metadata(&path).unwrap().len();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(len + 5 * 4096)
        .unwrap();
    let mut edit = RegionEdit::open(&path, limits).unwrap();
    assert_eq!(edit.source().free_sectors(), 5);
    edit.write_raw(ABSENT, u32::MAX, Compression::Lz4, &originals[1])
        .unwrap();
    edit.write(POS, 81, Compression::None, &[55; 4092]).unwrap();
    assert!(edit.delete(OTHER).unwrap());
    let report = edit.commit().unwrap();
    assert_eq!(report.records, 1023);
    assert_eq!(report.writes, 2);
    assert_eq!(report.deletions, 1);
    assert_eq!(report.after_bytes, len);
    assert_eq!(report.reclaimed_bytes(), 5 * 4096);
    assert!(report.staging_bytes > report.after_bytes);
    let mut result = Region::open(&path).unwrap();
    assert_eq!(result.free_sectors(), 0);
    assert_eq!(result.entry(OTHER).unwrap(), None);
    assert_eq!(result.read(POS, limits).unwrap().unwrap(), [55; 4092]);
    assert_eq!(result.entry(ABSENT).unwrap().unwrap().timestamp, u32::MAX);
    assert_eq!(
        result.read_raw(ABSENT, limits).unwrap().unwrap(),
        originals[1]
    );
    for slot in 1..1022 {
        let pos = region.chunk(slot);
        let current = result.entry(pos).unwrap().unwrap();
        assert_eq!(current.timestamp, u32::from(slot));
        assert_eq!(current.compression, codecs[usize::from(slot) % 4]);
        assert_eq!(
            result.read_raw(pos, limits).unwrap().unwrap(),
            originals[usize::from(slot)]
        );
    }
}

#[test]
fn corrupt_inputs_and_stale_sidecars_never_become_free_space() {
    let (dir, path) = source();
    let mut bytes = fs::read(&path).unwrap();
    let orphan = SMALL.sidecar(&path);
    fs::write(&orphan, b"unowned").unwrap();
    assert!(matches!(
        RegionEdit::open(&path, Limits::default()).unwrap_err().kind,
        ErrorKind::StaleSidecar
    ));
    assert_eq!(fs::read(&orphan).unwrap(), b"unowned");
    fs::remove_file(orphan).unwrap();
    let limits = Limits {
        max_decoded: 1,
        ..Limits::default()
    };
    assert!(matches!(
        RegionEdit::open(&path, limits).unwrap_err().kind,
        ErrorKind::DecodedLimit
    ));
    bytes[8197] ^= 0x80;
    fs::write(&path, &bytes).unwrap();
    assert!(RegionEdit::open(&path, Limits::default()).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(!dir.path().join(".r.-1.-1.mca.crabgen/staged").exists());
}

#[test]
fn duplicate_misplaced_and_damaged_changes_cannot_be_committed() {
    let (_dir, path) = source();
    let original = fs::read(&path).unwrap();
    let mut edit = RegionEdit::open(&path, Limits::default()).unwrap();
    assert!(edit.delete(POS).unwrap());
    assert!(matches!(
        edit.write(POS, 8, Compression::None, b"x")
            .unwrap_err()
            .kind,
        ErrorKind::Duplicate
    ));
    assert!(matches!(
        edit.commit().unwrap_err().kind,
        ErrorKind::FailedWrite
    ));
    assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Discarded);
    let mut edit = RegionEdit::open(&path, Limits::default()).unwrap();
    assert!(matches!(
        edit.delete(ChunkPos::new(31, 31)).unwrap_err().kind,
        ErrorKind::WrongRegion
    ));
    edit.abort().unwrap();
    let mut edit = RegionEdit::open(&path, Limits::default()).unwrap();
    edit.write_raw(POS, 8, Compression::Zlib, b"bad zlib")
        .unwrap();
    assert!(edit.commit().is_err());
    assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Discarded);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn changed_live_or_staged_bytes_abort_before_publication() {
    for live in [true, false] {
        let (_dir, path) = source();
        let mut expected = fs::read(&path).unwrap();
        let mut edit = RegionEdit::open(&path, Limits::default()).unwrap();
        edit.write(POS, 7, Compression::None, b"x").unwrap();
        let prepared = edit.prepare().unwrap();
        let selected = if live { &path } else { prepared.staged_path() };
        let mut changed = fs::read(selected).unwrap();
        changed[4096] ^= 1;
        fs::write(selected, &changed).unwrap();
        if live {
            expected = changed;
        }
        assert!(matches!(
            prepared.commit().unwrap_err().kind,
            ErrorKind::Changed
        ));
        assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Discarded);
        assert_eq!(fs::read(&path).unwrap(), expected);
    }
}

const KEEP: ChunkPos = ChunkPos::new(-8, -8);
const NEIGHBOR: ChunkPos = ChunkPos::new(0, -1);

fn with_sidecars() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(POS.region().file_name());
    let mut writer = RegionWriter::create(&path).unwrap();
    writer.write(POS, 91, Compression::Lz4, b"old").unwrap();
    // Small external stubs are legal. Retain a mixed set without allocating
    // megabytes per old file on every simulated interruption.
    for pos in [OTHER, SMALL, ABSENT, KEEP] {
        let entry = crate::Entry {
            pos,
            timestamp: 42,
            offset: 0,
            sectors: 1,
            compression: Compression::None,
            external: true,
            stored_len: 8,
        };
        writer.retain(entry, b"external").unwrap();
    }
    writer.finish().unwrap();
    fs::write(NEIGHBOR.sidecar(&path), b"other region").unwrap();
    (dir, path)
}

fn change(path: &Path) -> Result<EditReport, Error> {
    let mut edit = RegionEdit::open(path, Limits::default())?;
    edit.write(POS, 11, Compression::None, &vec![12; LARGE])?;
    edit.write(OTHER, 12, Compression::None, &vec![13; LARGE + 8])?;
    edit.write(SMALL, 13, Compression::Gzip, b"now inline")?;
    edit.delete(ABSENT)?;
    edit.commit()
}

#[test]
fn sidecar_transitions_delete_only_owned_payloads() {
    let (_dir, path) = with_sidecars();
    let report = change(&path).unwrap();
    assert_eq!(report.writes, 3);
    assert_eq!(report.deletions, 1);
    assert_eq!(report.reclaimed_bytes(), 0);
    let mut region = Region::open(&path).unwrap();
    region.audit_sidecars().unwrap();
    let limits = Limits::default();
    assert_eq!(region.entry(ABSENT).unwrap(), None);
    assert_eq!(region.read(SMALL, limits).unwrap().unwrap(), b"now inline");
    assert!(region.entry(KEEP).unwrap().unwrap().external);
    assert_eq!(region.read(KEEP, limits).unwrap().unwrap(), b"external");
    assert_eq!(region.entry(KEEP).unwrap().unwrap().timestamp, 42);
    assert!(region.read(POS, limits).unwrap().unwrap() == vec![12; LARGE]);
    assert!(region.read(OTHER, limits).unwrap().unwrap() == vec![13; LARGE + 8]);
    assert!(!SMALL.sidecar(&path).exists());
    assert!(!ABSENT.sidecar(&path).exists());
    assert_eq!(fs::read(NEIGHBOR.sidecar(&path)).unwrap(), b"other region");
}

fn root(path: &Path) -> PathBuf {
    path.with_file_name(".r.-1.-1.mca.crabgen")
}

type Contents = std::collections::BTreeMap<PathBuf, [u8; 32]>;

fn contents(path: &Path) -> Contents {
    use sha2::{Digest, Sha256};
    fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| {
            (
                PathBuf::from(entry.file_name()),
                Sha256::digest(fs::read(entry.path()).unwrap()).into(),
            )
        })
        .collect()
}

fn interrupt(n: usize) -> (TempDir, PathBuf) {
    let (dir, path) = with_sidecars();
    let (result, count) = injection::run(n, || change(&path));
    assert_eq!(count, n);
    assert!(
        result.unwrap_err().to_string().contains("injected"),
        "operation {n}"
    );
    (dir, path)
}

#[test]
#[ignore = "exhaustive I/O fault matrix, run with --release --ignored"]
fn every_mutation_and_each_rollback_step_is_recoverable() {
    let (_initial, original) = with_sidecars();
    let before = contents(&original);
    let (complete, steps) = injection::run(0, || change(&original));
    complete.unwrap();
    let after = contents(&original);
    let mut boundary = None;
    let mut outcomes = [0; 4];
    for n in 1..=steps {
        let (_dir, path) = interrupt(n);
        if root(&path).join("undo").exists() && contents(&path) == after {
            boundary = Some(n);
        }
        let recovery = RegionEdit::recover(&path).unwrap();
        let actual = contents(&path);
        match recovery {
            Recovery::Clean => {
                outcomes[0] += 1;
                assert!(actual == before || actual == after);
            }
            Recovery::Discarded => {
                outcomes[1] += 1;
                assert_eq!(actual, before);
            }
            Recovery::Restored => {
                outcomes[2] += 1;
                assert_eq!(actual, before);
            }
            Recovery::Committed => {
                outcomes[3] += 1;
                assert_eq!(actual, after);
            }
        }
        assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Clean);
        Region::open(&path).unwrap().audit_sidecars().unwrap();
    }
    assert!(!outcomes.contains(&0));
    let stop = boundary.unwrap();
    let (_dir, path) = interrupt(stop);
    let (recovery, recovery_steps) = injection::run(0, || RegionEdit::recover(&path));
    assert_eq!(recovery.unwrap(), Recovery::Restored);
    for n in 1..=recovery_steps {
        let (_dir, path) = interrupt(stop);
        let failure = injection::run(n, || RegionEdit::recover(&path))
            .0
            .unwrap_err();
        assert!(
            failure.to_string().contains("injected"),
            "recovery step {n}"
        );
        RegionEdit::recover(&path).unwrap();
        assert_eq!(contents(&path), before);
        assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Clean);
    }
    println!(
        "Publication boundaries {steps}, outcomes {outcomes:?}, recovery boundaries {recovery_steps}"
    );
}

fn interrupt_swap(path: &Path, point: &'static str) -> Error {
    let mut edit = RegionEdit::open(path, Limits::default()).unwrap();
    edit.write(POS, 981, Compression::Zlib, b"changed").unwrap();
    edit.write(SMALL, 13, Compression::None, b"now inline")
        .unwrap();
    assert!(edit.delete(OTHER).unwrap());
    injection::before(point, || edit.commit()).unwrap_err()
}

#[test]
fn interrupted_publication_and_cleanup_use_opposite_recovery_decisions() {
    for (point, decision) in [("undo", Recovery::Restored), ("done", Recovery::Committed)] {
        let (_dir, path) = with_sidecars();
        let original = contents(&path);
        let failure = interrupt_swap(&path, point);
        assert_eq!(
            matches!(failure.kind, ErrorKind::Committed(_)),
            decision == Recovery::Committed
        );
        let published = contents(&path);
        assert_ne!(original, published);
        assert_eq!(RegionEdit::recover(&path).unwrap(), decision);
        let expected = if decision == Recovery::Restored {
            &original
        } else {
            &published
        };
        assert_eq!(&contents(&path), expected);
        assert_eq!(RegionEdit::recover(&path).unwrap(), Recovery::Clean);
    }
}

#[test]
fn recovery_preflights_unexpected_changes_and_rejects_torn_journals() {
    for damage in [
        "unchanged",
        "missing_backup",
        "torn",
        "foreign",
        "oversized",
        "missing_journal",
        "tampered",
    ] {
        let (_dir, path) = with_sidecars();
        let before = contents(&path);
        interrupt_swap(&path, "undo");
        let workspace = root(&path);
        let journal = workspace.join("undo");
        let mut bytes = fs::read(&journal).unwrap();
        match damage {
            "unchanged" => fs::write(KEEP.sidecar(&path), b"other!!!").unwrap(),
            "missing_backup" => {
                fs::remove_file(workspace.join("backup").join(POS.region().file_name())).unwrap();
            }
            "missing_journal" => fs::remove_file(&journal).unwrap(),
            "torn" => fs::write(&journal, &bytes[..bytes.len() - 1]).unwrap(),
            "foreign" => fs::write(workspace.join("staged/foreign"), b"leave alone").unwrap(),
            "oversized" => File::options()
                .write(true)
                .open(&journal)
                .unwrap()
                .set_len(1_000_000)
                .unwrap(),
            "tampered" => {
                bytes[8] ^= 128;
                fs::write(&journal, bytes).unwrap();
            }
            _ => unreachable!(),
        }
        let present = contents(&path);
        assert_ne!(before, present);
        let failure = RegionEdit::recover(&path).unwrap_err();
        assert!(matches!(
            failure.kind,
            ErrorKind::Changed | ErrorKind::InvalidJournal
        ));
        assert_eq!(present, contents(&path));
        assert_eq!(journal.is_file(), damage != "missing_journal");
        if damage == "foreign" {
            assert_eq!(
                fs::read(workspace.join("staged/foreign")).unwrap(),
                b"leave alone"
            );
        }
    }
}

#[test]
fn structure_of_interrupted_journal_is_checked_even_with_valid_checksum() {
    use sha2::{Digest, Sha256};
    let (_dir, path) = with_sidecars();
    interrupt_swap(&path, "undo");
    let journal = root(&path).join("undo");
    let mut bytes = fs::read(&journal).unwrap();
    // A mismatched region cannot be moved into this workspace.
    bytes[8] ^= 128;
    let end = bytes.len() - 32;
    let hash = Sha256::digest(&bytes[..end]);
    bytes[end..].copy_from_slice(&hash);
    fs::write(journal, &bytes).unwrap();
    assert!(matches!(
        RegionEdit::recover(&path).unwrap_err().kind,
        ErrorKind::InvalidJournal
    ));
}

#[test]
fn unrecognized_workspace_is_never_adopted_or_reaped() {
    let (_dir, path) = source();
    let private = root(&path);
    fs::create_dir(&private).unwrap();
    fs::write(private.join("lock"), b"another program").unwrap();
    let original = contents(&path);
    assert!(matches!(
        RegionEdit::recover(&path).unwrap_err().kind,
        ErrorKind::InvalidJournal
    ));
    assert_eq!(fs::read(private.join("lock")).unwrap(), b"another program");
    assert_eq!(original, contents(&path));
}

#[cfg(unix)]
#[test]
fn symlink_to_an_unrelated_directory_is_not_a_workspace() {
    use std::os::unix::fs::symlink;
    let (_dir, path) = source();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("lock"), b"other").unwrap();
    symlink(outside.path(), root(&path)).unwrap();
    assert!(matches!(
        RegionEdit::recover(&path).unwrap_err().kind,
        ErrorKind::InvalidFile
    ));
    assert_eq!(fs::read(outside.path().join("lock")).unwrap(), b"other");
}

#[test]
fn deleting_last_record_preserves_existing_vacant_timestamps() {
    let (_dir, path) = source();
    let mut bytes = fs::read(&path).unwrap();
    bytes[4096..4100].copy_from_slice(&u32::MAX.to_be_bytes());
    fs::write(&path, &bytes).unwrap();
    let mut edit = RegionEdit::open(&path, Limits::default()).unwrap();
    assert_eq!(edit.source().timestamp(ABSENT).unwrap(), u32::MAX);
    assert!(!edit.delete(ABSENT).unwrap());
    assert!(edit.delete(OTHER).unwrap());
    assert!(edit.delete(POS).unwrap());
    let result = edit.commit().unwrap();
    assert_eq!(result.after_bytes, 8192);
    assert_eq!(result.records, 0);
    let reopened = Region::open(&path).unwrap();
    assert_eq!(reopened.timestamp(ABSENT).unwrap(), u32::MAX);
    assert_eq!(reopened.timestamp(POS).unwrap(), 0);
    assert_eq!(reopened.timestamp(OTHER).unwrap(), 0);
    assert!(reopened.timestamp(NEIGHBOR).is_err());
}
