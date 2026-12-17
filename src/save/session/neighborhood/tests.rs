//! Grouped read checks always use disposable synthetic worlds.

use super::{Cancellation, ChunkPos, Dimension, Error, Neighborhood, Session, Status, Store};
use crate::{
    profile::WorldSettings,
    save::{GENERATION, LEVEL, fresh},
};
use crabgen_anvil::{Compression, Region, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const FULL: ChunkPos = ChunkPos::new(-1, -1);
const PARTIAL: ChunkPos = ChunkPos::new(-2, -2);
const SUPPORT: ChunkPos = ChunkPos::new(0, 0);
const ABSENT: ChunkPos = ChunkPos::new(-3, -3);
const OTHER: ChunkPos = ChunkPos::new(-4, -4);

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let data =
        fresh::metadata(WorldSettings::normal(9), "Neighborhood fixture", [0, 70, 0]).unwrap();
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

fn path(root: &Path, store: Store, pos: ChunkPos) -> PathBuf {
    root.join(DIM.directory())
        .join(store.directory())
        .join(pos.region().file_name())
}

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
        "minecraft:noise_biomes"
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

fn store(root: &Path, kind: Store, positions: &[ChunkPos]) {
    let region = path(root, kind, positions[0]);
    fs::create_dir_all(region.parent().unwrap()).unwrap();
    let mut writer = RegionWriter::create(&region).unwrap();
    for &pos in positions {
        if pos == OTHER {
            writer.write(pos, 4, Compression::None, b"not NBT").unwrap();
            continue;
        }
        let mut fields = match kind {
            Store::Terrain => terrain(pos),
            Store::Entities => Compound::from([
                ("Position".into(), Tag::IntArray(vec![pos.x, pos.z])),
                ("Entities".into(), Tag::List(TagType::Compound, vec![])),
            ]),
            Store::Poi => Compound::from([("Sections".into(), Tag::Compound(Compound::new()))]),
        };
        fields.insert("DataVersion".into(), Tag::Int(5136));
        let bytes = encode(
            &Document {
                name: String::new(),
                root: fields,
            },
            Limits::default(),
        )
        .unwrap();
        writer.write(pos, 123, Compression::Zlib, &bytes).unwrap();
    }
    writer.finish().unwrap();
}

fn fixture() -> TempDir {
    let temp = world();
    let root = temp.path();
    store(root, Store::Terrain, &[FULL, PARTIAL, OTHER]);
    store(root, Store::Entities, &[FULL]);
    store(root, Store::Poi, &[FULL]);
    store(root, Store::Terrain, &[SUPPORT]);
    temp
}

fn preview(
    root: &Path,
    positions: impl IntoIterator<Item = ChunkPos>,
) -> Result<Neighborhood, Error> {
    Neighborhood::preview(root, DIM, positions, &Cancellation::default())
}

#[test]
fn exact_membership_and_identity_survive_lock_creation_and_reacquisition() {
    let temp = fixture();
    let root = temp.path();
    let before = preview(root, [FULL, PARTIAL, ABSENT, SUPPORT, FULL]).unwrap();
    assert!(!root.join("session.lock").exists());
    assert_eq!(before.status(FULL), Some(&Status::Full));
    assert_eq!(before.status(ABSENT), Some(&Status::Absent));
    assert_eq!(before.status(SUPPORT), Some(&Status::Full));
    assert_eq!(
        before.status(PARTIAL),
        Some(&Status::Partial("minecraft:noise_biomes".into()))
    );
    assert_eq!(before.status(OTHER), None);
    let stop = Cancellation::default();
    let guard = Session::acquire(root).unwrap();
    let current = Neighborhood::read(&guard, DIM, [ABSENT, PARTIAL, SUPPORT, FULL], &stop).unwrap();
    assert_eq!(before, current);
    drop(guard);
    let guard = Session::acquire(root).unwrap();
    before.revalidate(&guard, &stop).unwrap();
    assert_ne!(
        before.identity(),
        preview(root, [PARTIAL, SUPPORT, FULL]).unwrap().identity()
    );
    assert!(matches!(preview(root, [OTHER]), Err(Error::Record { .. })));
}

#[test]
fn unrequested_regions_are_excluded_but_replaced_store_files_are_not() {
    let temp = fixture();
    let root = temp.path();
    let before = preview(root, [FULL]).unwrap();
    let guard = Session::acquire(root).unwrap();
    let extra = path(root, Store::Terrain, SUPPORT);
    fs::rename(&extra, root.join("unrelated")).unwrap();
    let stop = Cancellation::default();
    before.revalidate(&guard, &stop).unwrap();
    let data = path(root, Store::Poi, FULL);
    let detached = root.join("detached");
    fs::rename(&data, &detached).unwrap();
    fs::copy(&detached, &data).unwrap();
    assert!(matches!(
        before.revalidate(&guard, &stop),
        Err(Error::Changed(_))
    ));
    assert_ne!(before.identity(), preview(root, [FULL]).unwrap().identity());
}

#[test]
fn hashes_unselected_external_payload_and_spare_sector_bytes() {
    let temp = fixture();
    let root = temp.path();
    let region = path(root, Store::Terrain, OTHER);
    let mut data = fs::read(&region).unwrap();
    let entry = Region::open(&region)
        .unwrap()
        .entry(OTHER)
        .unwrap()
        .unwrap();
    let offset = entry.offset as usize * 4096;
    data[offset..offset + 5].copy_from_slice(&[0, 0, 0, 1, 0x83]);
    data.extend_from_slice(&[0xad; 4096]);
    let external = region.with_file_name("c.-4.-4.mcc");
    fs::write(&external, b"payload").unwrap();
    fs::write(&region, &data).unwrap();
    let before = preview(root, [FULL]).unwrap();
    fs::write(&external, b"changed").unwrap();
    let after = preview(root, [FULL]).unwrap();
    assert_ne!(before.identity(), after.identity());
    *data.last_mut().unwrap() ^= 1;
    fs::write(region, &data).unwrap();
    assert_ne!(after.identity(), preview(root, [FULL]).unwrap().identity());
    fs::hard_link(&external, root.join("alias")).unwrap();
    assert!(preview(root, [FULL]).is_err());
}

#[test]
fn rejects_orphaned_optional_records_and_dangling_sidecars() {
    let temp = world();
    let root = temp.path();
    store(root, Store::Terrain, &[FULL]);
    store(root, Store::Entities, &[ABSENT]);
    assert!(matches!(
        preview(root, [FULL]),
        Err(Error::Unsupported { .. })
    ));
    let temp = world();
    let root = temp.path();
    let external = path(root, Store::Poi, OTHER).with_file_name("c.-4.-4.mcc");
    fs::create_dir_all(external.parent().unwrap()).unwrap();
    fs::write(external, b"dangling").unwrap();
    assert!(matches!(
        preview(root, [FULL]),
        Err(Error::Unsupported { .. })
    ));
}

#[test]
fn bounds_cancellation_and_empty_dimensions() {
    let temp = world();
    let root = temp.path();
    let square = || (-12..42).flat_map(|z| (-12..42).map(move |x| ChunkPos::new(x, z)));
    let full = preview(root, square()).unwrap();
    assert_eq!(full.status(ChunkPos::new(41, 41)), Some(&Status::Absent));
    assert_eq!(full.status(ChunkPos::new(42, 41)), None);
    let stop = Cancellation::default();
    let other = Neighborhood::preview(root, Dimension::End, square(), &stop).unwrap();
    assert_ne!(other.identity(), full.identity());
    assert!(preview(root, square().chain([ChunkPos::new(42, 41)])).is_err());
    assert!(preview(root, (0..10).map(|i| ChunkPos::new(i * 32, 0))).is_err());
    assert!(preview(root, [ChunkPos::new(i32::MAX, 0)]).is_err());
    assert!(!root.join("dimensions").exists());
    let guard = Session::acquire(root).unwrap();
    stop.cancel();
    assert!(matches!(
        full.revalidate(&guard, &stop),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        Neighborhood::preview(root, DIM, [FULL], &stop),
        Err(Error::Cancelled)
    ));
}

#[test]
fn pending_markers_and_other_world_roots_invalidate_coverage() {
    let temp = fixture();
    let root = temp.path();
    let before = preview(root, [FULL]).unwrap();
    let other = fixture();
    let guard = Session::acquire(other.path()).unwrap();
    assert!(matches!(
        before.revalidate(&guard, &Cancellation::default()),
        Err(Error::Changed(_))
    ));
    for name in [
        ".crabgen-maintenance",
        ".crabgen-expansion",
        ".crabgen-journal",
    ] {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("draft"), b"reserved").unwrap();
        assert!(preview(root, [FULL]).is_err());
        fs::remove_file(dir.join("draft")).unwrap();
    }
    let scratch = path(root, Store::Terrain, FULL).with_file_name(".r.-1.-1.mca.crabgen");
    fs::create_dir(&scratch).unwrap();
    fs::write(scratch.join("draft"), b"private").unwrap();
    assert!(preview(root, [FULL]).is_err());
}

#[test]
fn lock_loss_and_dangling_aliases_are_rejected() {
    let temp = fixture();
    let root = temp.path();
    let guard = Session::acquire(root).unwrap();
    let stop = Cancellation::default();
    let observed = Neighborhood::read(&guard, DIM, [FULL], &stop).unwrap();
    let lock = root.join("session.lock");
    #[cfg(unix)]
    {
        fs::rename(&lock, root.join("detached.lock")).unwrap();
        fs::write(&lock, b"replacement").unwrap();
        assert!(observed.revalidate(&guard, &stop).is_err());
    }
    #[cfg(windows)]
    {
        assert!(fs::rename(&lock, root.join("detached.lock")).is_err());
        let file = path(root, Store::Poi, FULL);
        let renamed = file.with_file_name("R.-1.-1.MCA");
        let scratch = root.join("case-change");
        fs::rename(&file, &scratch).unwrap();
        fs::rename(&scratch, &renamed).unwrap();
        assert!(observed.revalidate(&guard, &stop).is_err());
    }
}

#[test]
fn direct_and_indexed_sidecar_probes_agree_and_observe_cancellation() {
    let temp = world();
    let root = temp.path();
    let file = path(root, Store::Terrain, OTHER).with_file_name("c.-4.-4.mcc");
    let folder = file.parent().unwrap();
    fs::create_dir_all(folder).unwrap();
    fs::write(&file, b"small payload").unwrap();
    fs::write(folder.join("c.0.0.mcc"), b"unrelated").unwrap();
    let groups = super::Groups::from([((-1, -1), super::Group::default())]);
    let stop = Cancellation::default();
    let indexed = super::sidecars(folder, &groups, &stop).unwrap();
    assert_eq!(indexed, super::direct(folder, &groups, &stop).unwrap());
    assert_eq!(indexed.len(), 1);
    stop.cancel();
    assert!(matches!(
        super::direct(folder, &groups, &stop),
        Err(Error::Cancelled)
    ));
}
