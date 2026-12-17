//! Read-only inspections of synthetic saves and an opt-in stopped stock copy.
#[path = "inspect/commands.rs"]
mod commands;
use crabgen::{
    action::Cancellation,
    palette::{CELLS, Kind, Palette, State},
    profile::{Dimension, JAVA_26_4, WorldSettings},
    save::{
        self, Store, fresh,
        inspect::{self, Absence, Error, Problem},
    },
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

const DIM: Dimension = Dimension::Overworld;
const STOPPED: &str = "session.lock";

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let docs = fresh::metadata(WorldSettings::normal(23), "Inspect", [-1, 65, 7]).unwrap();
    for (name, document) in [
        (save::LEVEL, docs.level),
        (save::GENERATION, docs.generation),
    ] {
        let path = temp.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, encode_gzip(&document, Limits::default()).unwrap()).unwrap();
    }
    temp
}

fn store(root: &Path, dimension: Dimension, kind: Store) -> PathBuf {
    let path = root.join(dimension.directory()).join(kind.directory());
    fs::create_dir_all(&path).unwrap();
    path
}

fn encoded(mut fields: Compound) -> Vec<u8> {
    fields
        .entry("DataVersion".into())
        .or_insert(Tag::Int(JAVA_26_4.data_version()));
    encode(
        &Document {
            name: String::new(),
            root: fields,
        },
        Limits::default(),
    )
    .unwrap()
}

fn terrain(x: i32, dim: Dimension) -> Compound {
    let palette = |kind, id| {
        Palette::new(kind, vec![State::new(id)], vec![0; CELLS])
            .unwrap()
            .encode()
    };
    let air = palette(Kind::BlockStates, "minecraft:air");
    let plains = palette(Kind::Biomes, "minecraft:plains");
    let volume = JAVA_26_4.sections(dim);
    let sections = volume
        .clone()
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), air.clone()),
                ("biomes".into(), plains.clone()),
            ]))
        })
        .collect();
    Compound::from([
        ("xPos".into(), Tag::Int(x)),
        ("zPos".into(), Tag::Int(0)),
        ("yPos".into(), Tag::Int(i32::from(volume.start))),
        ("status".into(), Tag::String("minecraft:full".into())),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ])
}

fn file(folder: &Path, records: &[(i32, Vec<u8>)]) -> PathBuf {
    let path = folder.join(ChunkPos::new(records[0].0, 0).region().file_name());
    let mut writer = RegionWriter::create(&path).unwrap();
    for (x, bytes) in records {
        writer
            .write(ChunkPos::new(*x, 0), 1, Compression::None, bytes)
            .unwrap();
    }
    writer.finish().unwrap();
    path
}

fn strip(count: u32) -> Selection {
    let half = count * 8;
    Selection::centered(
        Shape::Rectangle,
        [-i32::try_from(half).unwrap(), 8],
        Size::Dimensions([2 * half, 16]),
    )
    .unwrap()
}

#[test]
fn discovery_and_absent_dimensions_are_read_only() {
    let temp = world();
    let root = temp.path();
    let nether = store(root, Dimension::Nether, Store::Terrain);
    file(&nether, &[(-1, encoded(terrain(-1, Dimension::Nether)))]);
    let profile = inspect::discover(root).unwrap();
    assert_eq!(profile.version, JAVA_26_4);
    assert_eq!(profile.settings, WorldSettings::normal(23));
    assert_eq!(profile.dimensions[1].stores, [Store::Terrain]);
    assert_eq!(profile.dimensions[2].stores, []);
    let stop = Cancellation::default();
    for (dim, full) in [(DIM, 0), (Dimension::Nether, 1), (Dimension::End, 0)] {
        let totals = inspect::scan(root, dim, Some(&strip(1)), &stop, |i| panic!("{i:?}")).unwrap();
        assert_eq!(totals.full, full);
        assert_eq!(totals.missing, Some(1 - full));
    }
    assert!(!root.join(STOPPED).exists());
    assert!(!root.join(save::OVERWORLD).exists());
    fs::create_dir(root.join("DIM-1")).unwrap();
    assert!(inspect::discover(root).is_err());
    assert!(inspect::scan(root, DIM, None, &stop, |_| {}).is_err());
    assert!(!root.join(STOPPED).exists());
}

#[test]
fn mixed_negative_slots_and_gaps_are_distinct() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    let mut partial = terrain(-2, DIM);
    partial.insert("status".into(), Tag::String("minecraft:terrain".into()));
    let mut old = terrain(-3, DIM);
    old.insert("DataVersion".into(), Tag::Int(1));
    let path = file(
        &folder,
        &[
            (-1, encoded(terrain(-1, DIM))),
            (-2, encoded(partial)),
            (-3, encoded(old)),
            (-4, b"bad NBT".to_vec()),
            (-5, encoded(terrain(8, DIM))),
        ],
    );
    let before = fs::read(&path).unwrap();
    let stop = Cancellation::default();
    let mut issues = Vec::new();
    let area = strip(34);
    let totals = inspect::scan(root, DIM, Some(&area), &stop, |issue| issues.push(issue)).unwrap();
    assert_eq!(
        (
            totals.requested,
            totals.full,
            totals.partial,
            totals.unresolved,
            totals.missing
        ),
        (Some(34), 1, 1, 3, Some(29))
    );
    assert_eq!(
        (totals.corrupt, totals.unsupported, totals.orphaned),
        (2, 1, 0)
    );
    assert_eq!(issues.len(), 4);
    assert!(
        issues
            .iter()
            .all(|i| i.path == path && i.store == Store::Terrain)
    );
    assert!(issues.iter().any(|i| i.pos == Some(ChunkPos::new(-2, 0))
        && matches!(&i.problem,Problem::Partial(status) if status=="minecraft:terrain")));
    let mut missing = Vec::new();
    for gap in inspect::missing(root, DIM, &area, &stop).unwrap() {
        let gap = gap.unwrap();
        assert_eq!(
            gap.reason,
            if gap.path == path {
                Absence::EmptySlots
            } else {
                Absence::NoFile
            }
        );
        missing.extend(gap.mask.chunks().map(|pos| pos.x));
    }
    missing.sort_unstable();
    assert_eq!(missing, (-34..=-6).collect::<Vec<_>>());
    let clean = inspect::scan(root, DIM, Some(&strip(1)), &stop, |i| panic!("{i:?}")).unwrap();
    assert_eq!((clean.full, clean.missing), (1, Some(0)));
    assert_eq!(fs::read(path).unwrap(), before);
    assert!(!root.join(STOPPED).exists());
}

#[test]
fn damaged_header_is_unresolved_and_unselected_files_are_skipped() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    file(&folder, &[(-1, encoded(terrain(-1, DIM)))]);
    fs::write(folder.join("r.-2.0.mca"), b"truncated").unwrap();
    let stop = Cancellation::default();
    let subset = inspect::scan(root, DIM, Some(&strip(2)), &stop, |i| panic!("{i:?}")).unwrap();
    assert_eq!(
        (subset.regions, subset.full, subset.missing),
        (1, 1, Some(1))
    );
    let report = inspect::scan(root, DIM, Some(&strip(35)), &stop, |i| {
        assert_eq!(i.pos, None);
        assert!(i.path.ends_with("r.-2.0.mca"));
    })
    .unwrap();
    assert_eq!(
        (report.corrupt, report.unresolved, report.missing),
        (1, 3, Some(31))
    );
    let all = inspect::scan(root, DIM, None, &stop, |_| {}).unwrap();
    assert_eq!(
        (all.requested, all.missing, all.full, all.unresolved),
        (None, None, 1, 1024)
    );
    let mut gaps = inspect::missing(root, DIM, &strip(35), &stop).unwrap();
    assert!(gaps.any(|g| matches!(g, Err(Error::Region(_)))));
}

fn entities(x: i32, items: Vec<Tag>) -> Vec<u8> {
    encoded(Compound::from([
        ("Position".into(), Tag::IntArray(vec![x, 0])),
        ("Entities".into(), Tag::List(TagType::Compound, items)),
    ]))
}

fn points(x: i32) -> Vec<u8> {
    let record = Tag::Compound(Compound::from([
        ("pos".into(), Tag::IntArray(vec![x, 0, 1])),
        ("type".into(), Tag::String("minecraft:home".into())),
        ("free_tickets".into(), Tag::Int(1)),
    ]));
    let section = Tag::Compound(Compound::from([(
        "Records".into(),
        Tag::List(TagType::Compound, vec![record]),
    )]));
    encoded(Compound::from([(
        "Sections".into(),
        Tag::Compound(Compound::from([("0".into(), section)])),
    )]))
}

#[test]
fn ancillary_damage_and_orphans_leave_terrain_counts_unchanged() {
    let temp = world();
    let root = temp.path();
    let terrain_folder = store(root, DIM, Store::Terrain);
    file(
        &terrain_folder,
        &[
            (-1, encoded(terrain(-1, DIM))),
            (-2, encoded(terrain(-2, DIM))),
        ],
    );
    let entity_folder = store(root, DIM, Store::Entities);
    file(
        &entity_folder,
        &[
            (-1, entities(-1, vec![])),
            (-2, entities(-2, vec![Tag::Compound(Compound::new())])),
            (-3, entities(-3, vec![])),
        ],
    );
    let poi_folder = store(root, DIM, Store::Poi);
    file(&poi_folder, &[(-1, points(-1)), (-2, points(-1))]);
    fs::write(poi_folder.join("c.-8.0.mcc"), b"stale").unwrap();
    fs::write(poi_folder.join("c.-37.0.mcc"), b"missing owner").unwrap();
    let mut diagnostics = Vec::new();
    let report = inspect::scan(root, DIM, None, &Cancellation::default(), |i| {
        diagnostics.push(i);
    })
    .unwrap();
    assert_eq!(
        (report.full, report.unresolved, report.entities, report.poi),
        (2, 0, 2, 1)
    );
    assert_eq!((report.corrupt, report.orphaned), (2, 3));
    assert!(
        diagnostics
            .iter()
            .any(|i| i.store == Store::Entities && matches!(i.problem, Problem::Orphan))
    );
    assert!(diagnostics.iter().any(|i| i.store == Store::Poi
        && i.pos == Some(ChunkPos::new(-2, 0))
        && matches!(i.problem, Problem::Corrupt(_))));
}

#[test]
fn valid_external_records_and_missing_payloads() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    let mut data = terrain(-1, DIM);
    data.insert("extra".into(), Tag::ByteArray(vec![0; 1_100_000]));
    file(&folder, &[(-1, encoded(data))]);
    let stop = Cancellation::default();
    let report = inspect::scan(root, DIM, None, &stop, |i| panic!("{i:?}")).unwrap();
    assert_eq!(report.full, 1);
    let sidecar = folder.join("c.-1.0.mcc");
    fs::remove_file(&sidecar).unwrap();
    let report = inspect::scan(root, DIM, Some(&strip(1)), &stop, |i| {
        assert_eq!(i.path, sidecar);
        assert_eq!(i.pos, Some(ChunkPos::new(-1, 0)));
    })
    .unwrap();
    assert_eq!(
        (report.unresolved, report.corrupt, report.missing),
        (1, 1, Some(0))
    );
}

#[test]
fn huge_empty_selection_can_be_paged_and_cancelled() {
    let temp = world();
    let root = temp.path();
    let area = Selection::centered(Shape::Square, [0, 0], Size::Side(59_999_968)).unwrap();
    let stop = Cancellation::default();
    let report = inspect::scan(root, DIM, Some(&area), &stop, |i| panic!("{i:?}")).unwrap();
    assert_eq!(report.missing, Some(area.chunk_count()));
    let mut gaps = inspect::missing(root, DIM, &area, &stop).unwrap();
    assert_eq!(gaps.next().unwrap().unwrap().reason, Absence::NoFile);
    stop.cancel();
    assert!(matches!(gaps.next(), Some(Err(Error::Cancelled))));
    assert!(gaps.next().is_none());
    assert!(matches!(
        inspect::scan(root, DIM, None, &stop, |_| {}),
        Err(Error::Cancelled)
    ));
}

#[test]
#[ignore = "requires CRABGEN_INSPECT_SAVE pointing at the stopped frozen 512-square pilot"]
fn stopped_pilot_inventory() {
    let source = PathBuf::from(std::env::var_os("CRABGEN_INSPECT_SAVE").unwrap());
    let private = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/runs/inspect-dev");
    fs::create_dir_all(&private).unwrap();
    let temp = tempfile::tempdir_in(private).unwrap();
    let root = temp.path();
    for name in [save::LEVEL, save::GENERATION] {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(source.join(name), path).unwrap();
    }
    for kind in [Store::Terrain, Store::Entities, Store::Poi] {
        let folder = store(root, DIM, kind);
        let from = source.join(save::OVERWORLD).join(kind.directory());
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), folder.join(entry.file_name())).unwrap();
        }
    }
    let stop = Cancellation::default();
    let all = inspect::scan(root, DIM, None, &stop, |i| {
        assert!(matches!(i.problem, Problem::Partial(_)), "{i:?}");
    })
    .unwrap();
    eprintln!("{all:?}");
    assert!(all.full >= 1024 && all.partial > 0 && all.entities > 0 && all.poi > 0);
    let area = Selection::centered(Shape::Square, [16_384; 2], Size::Side(512)).unwrap();
    let selection = inspect::scan(root, DIM, Some(&area), &stop, |i| panic!("{i:?}")).unwrap();
    assert_eq!((selection.full, selection.missing), (1024, Some(0)));
    assert!(
        inspect::missing(root, DIM, &area, &stop)
            .unwrap()
            .next()
            .is_none()
    );
    assert!(!root.join(STOPPED).exists());
}
