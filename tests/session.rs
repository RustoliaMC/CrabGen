//! All writer ownership tests use private, disposable save directories.
use crabgen::{
    action::Cancellation,
    palette::{CELLS, Kind, Palette, State},
    profile::{Dimension, JAVA_26_4, Preset, WorldSettings},
    save::{
        self, fresh,
        session::{Error, Session, Status},
    },
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::{TempDir, tempdir};

fn write(root: &Path, relative: &str, doc: &Document) {
    let file = root.join(relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, encode_gzip(doc, Limits::default()).unwrap()).unwrap();
}

fn world_with(settings: WorldSettings) -> TempDir {
    let root = tempdir().unwrap();
    let data = fresh::metadata(settings, "Session test", [0, 70, 0]).unwrap();
    write(root.path(), save::LEVEL, &data.level);
    write(root.path(), save::GENERATION, &data.generation);
    root
}

fn world() -> TempDir {
    world_with(WorldSettings::normal(0))
}

fn nested<'a>(parent: &'a mut Compound, key: &str) -> &'a mut Compound {
    let Some(Tag::Compound(result)) = parent.get_mut(key) else {
        panic!("fixture field {key}")
    };
    result
}

#[test]
fn session_guards_only_one_root_and_never_truncates_a_marker() {
    let first = world();
    let second = world();
    let lock = first.path().join("session.lock");
    fs::write(&lock, "preserved bytes").unwrap();
    let guard = Session::acquire(first.path()).unwrap();
    assert_eq!(guard.root(), first.path().canonicalize().unwrap());
    assert_eq!(guard.settings(), WorldSettings::normal(0));
    let independent = Session::acquire(second.path()).unwrap();
    assert!(matches!(
        Session::acquire(first.path().join(".")),
        Err(Error::Busy(_))
    ));
    assert!(matches!(
        Session::acquire(guard.root()),
        Err(Error::Busy(_))
    ));
    guard.revalidate().unwrap();
    assert_eq!(
        save::inspect(first.path()).unwrap().settings,
        guard.settings()
    );
    drop(guard);
    assert_eq!(fs::read(lock).unwrap(), b"preserved bytes");
    drop(Session::acquire(first.path()).unwrap());
    independent.revalidate().unwrap();
}

#[test]
fn all_supported_presets_are_valid_on_an_empty_save() {
    for preset in [
        Preset::Normal,
        Preset::LargeBiomes,
        Preset::Amplified,
        Preset::Superflat,
    ] {
        let settings = WorldSettings {
            preset,
            structures: false,
            ..WorldSettings::normal(-82)
        };
        let root = world_with(settings);
        let session = Session::acquire(root.path()).unwrap();
        assert_eq!(session.settings(), settings);
        for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let area = Selection::centered(Shape::Square, [0; 2], Size::Side(59_999_968)).unwrap();
            let counts = session
                .preflight(dim, &area, &Cancellation::default())
                .unwrap();
            assert_eq!(counts.full, 0);
            assert_eq!(counts.missing, area.chunk_count());
            assert_eq!(
                session.slot(dim, ChunkPos::new(-10, 10)).unwrap(),
                Status::Absent
            );
        }
    }
}

#[test]
fn metadata_changes_and_replaced_paths_invalidate_the_session() {
    let temp = world();
    let root = temp.path();
    let guard = Session::acquire(root).unwrap();
    let changed = fresh::metadata(WorldSettings::normal(1), "Different", [0, 70, 0]).unwrap();
    write(root, save::GENERATION, &changed.generation);
    assert!(matches!(guard.revalidate(), Err(Error::Changed(_))));
    drop(guard);
    let guard = Session::acquire(root).unwrap();
    fs::rename(root.join(save::LEVEL), root.join("level.previous")).unwrap();
    fs::copy(root.join("level.previous"), root.join(save::LEVEL)).unwrap();
    assert!(matches!(guard.revalidate(), Err(Error::Changed(_))));
}

#[test]
fn layout_and_hard_links_are_checked_before_lock_creation() {
    for bad in [
        "DIM-1",
        "region",
        "dimensions/custom",
        "dimensions/minecraft/moon",
        "datapacks/addon",
        "dimensions/minecraft/the_end/level.dat",
    ] {
        let temp = world();
        let root = temp.path();
        fs::create_dir_all(root.join(bad)).unwrap();
        let error = Session::acquire(root).unwrap_err();
        assert!(
            error.to_string().contains(bad.rsplit('/').next().unwrap()),
            "{error}"
        );
        assert!(!root.join("session.lock").exists());
    }
    let temp = world();
    fs::hard_link(
        temp.path().join(save::LEVEL),
        temp.path().join("metadata-alias"),
    )
    .unwrap();
    assert!(
        Session::acquire(temp.path())
            .unwrap_err()
            .to_string()
            .contains("hard links")
    );
    assert!(!temp.path().join("session.lock").exists());
}

#[cfg(unix)]
#[test]
fn redirected_directories_and_detached_locks_are_rejected() {
    use std::os::unix::fs::symlink;
    let temp = world();
    let other = world();
    let redirected = temp.path().join("dimensions");
    symlink(other.path(), &redirected).unwrap();
    assert!(Session::acquire(temp.path()).is_err());
    fs::remove_file(redirected).unwrap();
    let owner = Session::acquire(temp.path()).unwrap();
    let lock = temp.path().join("session.lock");
    fs::rename(&lock, temp.path().join("detached")).unwrap();
    fs::write(&lock, b"").unwrap();
    assert!(matches!(owner.revalidate(), Err(Error::Changed(_))));
}

#[test]
fn reject_unknown_generation_settings_and_active_packs() {
    let temp = world();
    let root = temp.path();
    let metadata = save::inspect(root).unwrap();
    for key in [
        "WorldGenSettings",
        "version_history",
        "enabled_features",
        "WasModded",
    ] {
        let mut level = metadata.level.clone();
        nested(&mut level.root, "Data").insert(key.into(), Tag::Byte(1));
        write(root, save::LEVEL, &level);
        let error = Session::acquire(root).unwrap_err();
        assert!(error.to_string().contains(key), "{error}");
    }
    let mut level = metadata.level.clone();
    let packs = nested(nested(&mut level.root, "Data"), "DataPacks");
    packs.insert(
        "Enabled".into(),
        Tag::List(TagType::String, vec![Tag::String("file/custom".into())]),
    );
    write(root, save::LEVEL, &level);
    assert!(
        Session::acquire(root)
            .unwrap_err()
            .to_string()
            .contains("DataPacks.Enabled")
    );
    write(root, save::LEVEL, &metadata.level);
    let mut generation = metadata.generation;
    let dimensions = nested(nested(&mut generation.root, "data"), "dimensions");
    nested(nested(dimensions, "minecraft:the_end"), "generator")
        .insert("custom_generation".into(), Tag::Int(1));
    write(root, save::GENERATION, &generation);
    assert!(
        Session::acquire(root)
            .unwrap_err()
            .to_string()
            .contains("custom_generation")
    );
    assert!(!root.join("session.lock").exists());
}

fn java_path() -> PathBuf {
    env::var_os("JAVA_HOME").map_or_else(
        || "java".into(),
        |home| {
            PathBuf::from(home)
                .join("bin")
                .join(if cfg!(windows) { "java.exe" } else { "java" })
        },
    )
}

fn probe(root: &Path, stock: bool) {
    // SessionProbe refuses to run on a world without this private marker.
    fs::write(root.join(".crabgen-session-probe"), b"").unwrap();
    let mut command = Command::new(java_path());
    command
        .current_dir(root)
        .args(["-Xmx384m", "-XX:ActiveProcessorCount=2"]);
    if stock {
        command
            .arg("-cp")
            .arg(env::var_os("CRABGEN_SESSION_CP").unwrap());
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/vanilla/SessionProbe.java");
    let mut child = command
        .arg(source)
        .arg(root)
        .arg(if stock { "stock" } else { "channel" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut check = |event: &str, expected: &str| {
        writeln!(input, "{event}").unwrap();
        input.flush().unwrap();
        for line in lines.by_ref() {
            let line = line.unwrap();
            if let Some(reply) = line.strip_prefix("SESSION:") {
                assert_eq!(reply, expected);
                return;
            }
        }
        panic!("Missing Java response to {event}");
    };
    check("claim", "owned");
    assert!(matches!(Session::acquire(root), Err(Error::Busy(_))));
    check("release", "released");
    let session = Session::acquire(root).unwrap();
    check("claim", "busy");
    assert!(matches!(Session::acquire(root), Err(Error::Busy(_))));
    session.revalidate().unwrap();
    // A failed second open and the revalidation handles must not release
    // the first writer, especially with Linux process-associated locks.
    check("claim", "busy");
    drop(session);
    check("claim", "owned");
    check("release", "released");
    drop(input);
    assert!(child.wait().unwrap().success());
    drop(Session::acquire(root).unwrap());
}

#[test]
fn java_channel_and_rust_exclude_each_other_when_java_is_available() {
    if let Err(error) = Command::new(java_path()).arg("-version").output() {
        if error.kind() == io::ErrorKind::NotFound {
            return;
        }
        panic!("Java startup failed: {error}");
    }
    let temp = world();
    fs::write(temp.path().join("session.lock"), "☃").unwrap();
    probe(temp.path(), false);
}

#[test]
#[ignore = "requires CRABGEN_SESSION_CP and CRABGEN_SESSION_SAVE (stopped pilot)"]
fn stock_directory_lock_on_isolated_copy() {
    let from = PathBuf::from(env::var_os("CRABGEN_SESSION_SAVE").unwrap());
    let private = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/runs/session-dev");
    fs::create_dir_all(&private).unwrap();
    let temp = tempfile::tempdir_in(private).unwrap();
    let root = temp.path();
    for name in [save::LEVEL, save::GENERATION, "session.lock"] {
        let dest = root.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(from.join(name), dest).unwrap();
    }
    for folder in ["region", "entities", "poi"] {
        let path = Path::new(save::OVERWORLD).join(folder).join("r.31.31.mca");
        if from.join(&path).exists() {
            fs::create_dir_all(root.join(&path).parent().unwrap()).unwrap();
            fs::copy(from.join(&path), root.join(path)).unwrap();
        }
    }
    let area = Selection::centered(Shape::Square, [16_256; 2], Size::Side(256)).unwrap();
    let before = Session::acquire(root)
        .unwrap()
        .preflight(Dimension::Overworld, &area, &Cancellation::default())
        .unwrap();
    assert_eq!(before.full, 256);
    probe(root, true);
    let after = Session::acquire(root)
        .unwrap()
        .preflight(Dimension::Overworld, &area, &Cancellation::default())
        .unwrap();
    assert_eq!(before, after);
}

const TARGET: ChunkPos = ChunkPos::new(-1, 0);

fn record(status: &str) -> Document {
    let palette = |kind, id| {
        Palette::new(kind, vec![State::new(id)], vec![0; CELLS])
            .unwrap()
            .encode()
    };
    let air = palette(Kind::BlockStates, "minecraft:air");
    let plains = palette(Kind::Biomes, "minecraft:plains");
    let sections = JAVA_26_4
        .overworld_sections()
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), air.clone()),
                ("biomes".into(), plains.clone()),
            ]))
        })
        .collect();
    Document {
        name: String::new(),
        root: Compound::from([
            ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
            ("xPos".into(), Tag::Int(TARGET.x)),
            ("zPos".into(), Tag::Int(TARGET.z)),
            ("yPos".into(), Tag::Int(-4)),
            ("status".into(), Tag::String(status.into())),
            ("sections".into(), Tag::List(TagType::Compound, sections)),
        ]),
    }
}

fn add(root: &Path, store: &str, document: &Document) {
    let folder = root.join(save::OVERWORLD).join(store);
    fs::create_dir_all(&folder).unwrap();
    let mut file = RegionWriter::create(folder.join(TARGET.region().file_name())).unwrap();
    let bytes = encode(document, Limits::default()).unwrap();
    file.write(TARGET, 1, Compression::Zlib, &bytes).unwrap();
    file.finish().unwrap();
}

fn selected() -> Selection {
    Selection::centered(Shape::Rectangle, [0, 8], Size::Dimensions([32, 16])).unwrap()
}

#[test]
fn partials_are_distinct_from_missing_and_full_and_block_writes() {
    for status in [
        "minecraft:full",
        "minecraft:terrain",
        "minecraft:structure_starts",
    ] {
        let temp = world();
        add(temp.path(), "region", &record(status));
        let session = Session::acquire(temp.path()).unwrap();
        let dim = Dimension::Overworld;
        assert_eq!(
            session.slot(dim, ChunkPos::new(0, 0)).unwrap(),
            Status::Absent
        );
        let slot = session.slot(dim, TARGET).unwrap();
        let scan = session.preflight(dim, &selected(), &Cancellation::default());
        if status == "minecraft:full" {
            assert_eq!(slot, Status::Full);
            let counts = scan.unwrap();
            assert_eq!((counts.requested, counts.full, counts.missing), (2, 1, 1));
        } else {
            assert_eq!(slot, Status::Partial(status.into()));
            assert!(matches!(scan,Err(Error::Partial{pos,..}) if pos==TARGET));
        }
        let cancelled = Cancellation::default();
        cancelled.cancel();
        assert!(matches!(
            session.preflight(dim, &selected(), &cancelled),
            Err(Error::Cancelled)
        ));
    }
}

#[test]
fn reject_mixed_versions_legacy_blending_and_foreign_slots() {
    for (key, value) in [
        ("DataVersion", Tag::Int(1)),
        ("status", Tag::String("unknown".into())),
        ("xPos", Tag::Int(2)),
        ("blending_data", Tag::Compound(Compound::new())),
        ("below_zero_retrogen", Tag::Compound(Compound::new())),
        ("UpgradeData", Tag::Compound(Compound::new())),
    ] {
        let temp = world();
        let mut terrain = record("minecraft:full");
        terrain.root.insert(key.into(), value);
        add(temp.path(), "region", &terrain);
        let session = Session::acquire(temp.path()).unwrap();
        let error = session
            .preflight(Dimension::Overworld, &selected(), &Cancellation::default())
            .unwrap_err();
        assert!(error.to_string().contains("r.-1.0.mca"), "{key} {error}");
        assert!(error.to_string().contains("(-1, 0)"), "{key} {error}");
    }
}

#[test]
fn reject_orphaned_and_incompatible_related_records() {
    let mut entities = Document::default();
    entities
        .root
        .insert("DataVersion".into(), Tag::Int(JAVA_26_4.data_version()));
    entities
        .root
        .insert("Position".into(), Tag::IntArray(vec![-1, 0]));
    entities
        .root
        .insert("Entities".into(), Tag::List(TagType::Compound, vec![]));
    let temp = world();
    let root = temp.path();
    add(root, "entities", &entities);
    let dim = Dimension::Overworld;
    let session = Session::acquire(root).unwrap();
    assert!(session.slot(dim, TARGET).is_err());
    assert!(
        session
            .preflight(dim, &selected(), &Cancellation::default())
            .is_err()
    );
    drop(session);
    add(root, "region", &record("minecraft:full"));
    let session = Session::acquire(root).unwrap();
    assert_eq!(session.slot(dim, TARGET).unwrap(), Status::Full);
    drop(session);
    add(root, "poi", &entities);
    let session = Session::acquire(root).unwrap();
    assert!(session.slot(dim, TARGET).is_err());
    assert!(
        session
            .preflight(dim, &selected(), &Cancellation::default())
            .is_err()
    );
}

#[test]
fn stale_external_payload_prevents_filling_an_empty_slot() {
    let temp = world();
    let folder = temp.path().join(save::OVERWORLD).join("region");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("c.-1.0.mcc"), b"unused").unwrap();
    let session = Session::acquire(temp.path()).unwrap();
    assert!(session.slot(Dimension::Overworld, TARGET).is_err());
    assert!(
        session
            .preflight(Dimension::Overworld, &selected(), &Cancellation::default())
            .is_err()
    );
}
