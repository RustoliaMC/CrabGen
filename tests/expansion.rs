//! Public expansion workflow on private, disposable native worlds.

use crabgen::{
    action::Cancellation,
    expand::{Error, Progress, Request},
    profile::{Dimension, Preset, WorldSettings},
    save::{self, fresh, proto},
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, Region, RegionWriter};
use crabgen_nbt::{Compound, Limits, Tag, encode, encode_gzip};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

fn square(side: u32) -> Selection {
    Selection::centered(Shape::Square, [0, 0], Size::Side(side)).unwrap()
}

fn setup() -> (TempDir, Request) {
    let dir = tempdir().unwrap();
    let settings = WorldSettings {
        preset: Preset::Superflat,
        structures: false,
        ..WorldSettings::normal(i64::MIN)
    };
    let docs = fresh::metadata(settings, "Do not change", [-16, -60, 32]).unwrap();
    for (relative, doc) in [
        (save::LEVEL, docs.level),
        (save::GENERATION, docs.generation),
    ] {
        let path = dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, encode_gzip(&doc, Limits::default()).unwrap()).unwrap();
    }
    fs::create_dir(dir.path().join("players")).unwrap();
    fs::write(dir.path().join("players/do-not-touch"), b"inventory").unwrap();
    let req = Request {
        world: dir.path().to_owned(),
        data: dir.path().join("missing"),
        dimension: Dimension::Overworld,
        area: square(32),
        threads: 2.try_into().unwrap(),
    };
    (dir, req)
}

fn region(root: &Path, at: ChunkPos) -> PathBuf {
    root.join(Dimension::Overworld.directory())
        .join("region")
        .join(at.region().file_name())
}

fn put(root: &Path, at: ChunkPos, full: bool) -> Vec<u8> {
    let mut doc = proto::structure_starts(
        Dimension::Overworld,
        [at.x, at.z],
        Compound::from([
            ("starts".into(), Tag::Compound(Compound::new())),
            ("References".into(), Tag::Compound(Compound::new())),
        ]),
    )
    .unwrap();
    if full {
        doc.root
            .insert("status".into(), Tag::String("minecraft:full".into()));
    }
    doc.root
        .insert("PlayerEdit".into(), Tag::String("keep".into()));
    let bytes = encode(&doc, Limits::default()).unwrap();
    let path = region(root, at);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut writer = RegionWriter::create(path).unwrap();
    writer.write(at, 47, Compression::Zlib, &bytes).unwrap();
    writer.finish().unwrap();
    bytes
}

fn read(root: &Path, at: ChunkPos) -> (u32, Vec<u8>) {
    let mut file = Region::open(region(root, at)).unwrap();
    (
        file.timestamp(at).unwrap(),
        file.read(at, crabgen_anvil::Limits::default())
            .unwrap()
            .unwrap(),
    )
}

#[test]
fn preview_is_read_only_and_approval_pins_every_input() {
    let (dir, mut req) = setup();
    let stop = Cancellation::default();
    let first = req.preview(&stop).unwrap();
    assert_eq!(first.settings.seed, i64::MIN);
    assert_eq!((first.targets.missing, first.support.missing), (4, 572));
    assert_eq!(req.preview(&stop).unwrap(), first);
    assert!(first.to_string().contains("Approval token "));
    req.area = Selection::centered(Shape::Circle, [0, 0], Size::Side(32)).unwrap();
    assert_ne!(first.token, req.preview(&stop).unwrap().token);
    req.area = square(32);
    req.threads = 1.try_into().unwrap();
    assert_ne!(first.token, req.preview(&stop).unwrap().token);
    req.threads = 2.try_into().unwrap();
    put(dir.path(), ChunkPos::new(-1, -1), true);
    assert!(matches!(
        req.apply(first.token, &stop, |_| {}),
        Err(Error::Approval)
    ));
    assert!(!dir.path().join("session.lock").exists());
    stop.cancel();
    assert!(matches!(req.preview(&stop), Err(Error::Cancelled)));
}

#[test]
fn existing_full_target_skips_without_cache_or_lock() {
    let (dir, mut req) = setup();
    let at = ChunkPos::new(-1, -1);
    let expected = put(dir.path(), at, true);
    req.area = Selection::centered(Shape::Square, [-8, -8], Size::Side(16)).unwrap();
    let stop = Cancellation::default();
    let first = req.preview(&stop).unwrap();
    assert!(!first.needs_work());
    let report = req
        .apply(first.token, &stop, |phase| {
            assert_eq!(phase, Progress::Checking);
        })
        .unwrap();
    assert!(report.completed());
    assert_eq!((report.skipped, report.saved, report.support), (1, 0, 0));
    assert_eq!(read(dir.path(), at), (47, expected));
    assert!(!dir.path().join("session.lock").exists());
}

fn cache() -> PathBuf {
    env::var_os("CRABGEN_DATA").unwrap().into()
}

#[test]
#[ignore = "requires verified 26.4 data with reports"]
fn add_and_expand_a_rectangle_then_skip_without_regenerating() {
    let (dir, mut req) = setup();
    let file = dir.path().join(save::LEVEL);
    let mut doc = crabgen_nbt::decode_gzip(&fs::read(&file).unwrap(), Limits::default()).unwrap();
    let Some(Tag::Compound(data)) = doc.root.get_mut("Data") else {
        panic!("metadata");
    };
    data.insert("Time".into(), Tag::Long(543));
    fs::write(&file, encode_gzip(&doc, Limits::default()).unwrap()).unwrap();
    let level = fs::read(dir.path().join(save::LEVEL)).unwrap();
    let generation = fs::read(dir.path().join(save::GENERATION)).unwrap();
    req.data = cache();
    let stop = Cancellation::default();
    let start = req.preview(&stop).unwrap();
    let result = req.apply(start.token, &stop, |_| {}).unwrap();
    assert!(result.completed());
    assert_eq!((result.saved, result.skipped, result.support), (4, 0, 572));
    assert!(matches!(
        req.apply(start.token, &stop, |_| {}),
        Err(Error::Approval)
    ));
    let at = ChunkPos::new(-1, 0);
    let existing = read(dir.path(), at);
    for p in [at, ChunkPos::new(2, 1), ChunkPos::new(-8, -6)] {
        let (_, bytes) = read(dir.path(), p);
        assert_eq!(
            crabgen_nbt::decode(&bytes, Limits::default()).unwrap().root["LastUpdate"],
            Tag::Long(543)
        );
    }
    req.area = square(64);
    let next = req.preview(&stop).unwrap();
    assert_eq!((next.targets.full, next.targets.partial), (4, 12));
    let mut replayed = false;
    let result = req
        .apply(next.token, &stop, |phase| {
            replayed |= matches!(phase, Progress::Replaying(_));
        })
        .unwrap();
    assert!(replayed);
    assert_eq!((result.saved, result.skipped), (12, 4));
    assert!(result.completed());
    assert_eq!(read(dir.path(), at), existing);
    assert_eq!(fs::read(dir.path().join(save::LEVEL)).unwrap(), level);
    assert_eq!(
        fs::read(dir.path().join(save::GENERATION)).unwrap(),
        generation
    );
    assert_eq!(
        fs::read(dir.path().join("players/do-not-touch")).unwrap(),
        b"inventory"
    );
    let repeated = req.preview(&stop).unwrap();
    assert_eq!(repeated.targets.full, 16);
    let done = req
        .apply(repeated.token, &stop, |p| assert_eq!(p, Progress::Checking))
        .unwrap();
    assert_eq!((done.skipped, done.saved), (16, 0));
}

#[test]
#[ignore = "requires verified 26.4 data with reports"]
fn reject_modified_partial_before_any_region_commit() {
    let (dir, mut req) = setup();
    let victim = ChunkPos::new(0, 0);
    let bytes = put(dir.path(), victim, false);
    let stop = Cancellation::default();
    req.data = cache();
    let review = req.preview(&stop).unwrap();
    assert_eq!(review.targets.partial, 1);
    let error = req
        .apply(review.token, &stop, |phase| {
            assert!(!matches!(phase, Progress::Committed(..)));
        })
        .unwrap_err();
    assert!(
        matches!(error, Error::Journal(save::journal::Error::Baseline(_))),
        "{error}"
    );
    assert_eq!(read(dir.path(), victim), (47, bytes));
    assert!(!region(dir.path(), ChunkPos::new(-1, -1)).exists());
}

#[test]
#[ignore = "requires verified 26.4 data with reports"]
fn cancellation_keeps_only_acknowledged_groups() {
    let (dir, mut req) = setup();
    req.data = cache();
    let at = ChunkPos::new(0, 0);
    let bytes = put(dir.path(), at, true);
    let stop = Cancellation::default();
    let review = req.preview(&stop).unwrap();
    let report = req
        .apply(review.token, &stop, |p| {
            if matches!(p, Progress::Committed(1, _)) {
                stop.cancel();
            }
        })
        .unwrap();
    assert!(!report.completed());
    assert_eq!((report.saved, report.groups, report.total), (1, 1, 4));
    assert_eq!(read(dir.path(), at), (47, bytes));
    assert!(!save::expansion::pending(dir.path()).unwrap());
    assert_eq!(
        req.preview(&Cancellation::default()).unwrap().targets.full,
        2
    );
}
