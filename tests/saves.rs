//! End-to-end, synthetic vanilla records for the stopped-world reader.

use crabgen::{
    ChunkPlan,
    profile::WorldSettings,
    save::{self, Coverage, GENERATION, LEVEL, OVERWORLD, RecordError, SaveError},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{fs, path::Path, process::Command};
use tempfile::{TempDir, tempdir};

fn compound<const N: usize>(tags: [(&str, Tag); N]) -> Tag {
    Tag::Compound(tags.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn string(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

fn metadata(path: &Path, root: Compound) {
    let doc = Document {
        name: String::new(),
        root,
    };
    fs::write(path, encode_gzip(&doc, Limits::default()).unwrap()).unwrap();
}

fn world() -> TempDir {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("data/minecraft")).unwrap();
    let version = compound([("Id", Tag::Int(5136)), ("Name", string("26.4"))]);
    let packs = compound([(
        "Enabled",
        Tag::List(TagType::String, vec![string("vanilla")]),
    )]);
    let data = compound([
        ("DataVersion", Tag::Int(5136)),
        ("Version", version),
        ("DataPacks", packs),
    ]);
    metadata(&root.join(LEVEL), Compound::from([("Data".into(), data)]));
    let name = string("minecraft:overworld");
    let biome = compound([
        ("type", string("minecraft:multi_noise")),
        ("preset", name.clone()),
    ]);
    let generator = compound([
        ("type", string("minecraft:noise")),
        ("settings", name.clone()),
        ("biome_source", biome),
    ]);
    let dim = compound([("type", name), ("generator", generator)]);
    let data = compound([
        ("seed", Tag::Long(0)),
        ("generate_structures", Tag::Byte(1)),
        ("dimensions", compound([("minecraft:overworld", dim)])),
    ]);
    metadata(
        &root.join(GENERATION),
        Compound::from([
            ("DataVersion".into(), Tag::Int(5136)),
            ("data".into(), data),
        ]),
    );
    dir
}

fn terrain() -> Document {
    let palette = |name| compound([("palette", Tag::List(TagType::String, vec![string(name)]))]);
    let sections = (-4..20)
        .map(|y| {
            compound([
                ("Y", Tag::Byte(y)),
                ("block_states", palette("minecraft:air")),
                ("biomes", palette("minecraft:plains")),
            ])
        })
        .collect();
    Document {
        name: String::new(),
        root: Compound::from([
            ("DataVersion".into(), Tag::Int(5136)),
            ("status".into(), string("minecraft:full")),
            ("xPos".into(), Tag::Int(-1)),
            ("zPos".into(), Tag::Int(-1)),
            ("yPos".into(), Tag::Int(-4)),
            ("sections".into(), Tag::List(TagType::Compound, sections)),
        ]),
    }
}

fn put(root: &Path, doc: &Document) {
    let folder = root.join(OVERWORLD).join("region");
    fs::create_dir_all(&folder).unwrap();
    let pos = ChunkPos::new(-1, -1);
    let mut writer = RegionWriter::create(folder.join(pos.region().file_name())).unwrap();
    writer
        .write(
            pos,
            1,
            Compression::Zlib,
            &encode(doc, Limits::default()).unwrap(),
        )
        .unwrap();
    writer.finish().unwrap();
}

fn verify(root: &Path) -> Result<Coverage, SaveError> {
    let plan = ChunkPlan::square(1, -1, -1).unwrap();
    save::verify(root, WorldSettings::normal(0), &plan)
}

#[test]
fn full_negative_slot_and_optional_stores() {
    let world = world();
    let root = world.path();
    put(root, &terrain());
    assert_eq!(
        verify(root).unwrap(),
        Coverage {
            terrain: 1,
            entities: 0,
            poi: 0
        }
    );
    let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg("verify")
        .arg(root)
        .args(["1", "-1", "-1", "--seed", "0"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(!root.join("session.lock").exists());
    assert!(!root.join(OVERWORLD).join("poi").exists());
    let plan = ChunkPlan::square(1, -32, -32).unwrap();
    assert!(matches!(
        save::verify(root, WorldSettings::normal(0), &plan),
        Err(SaveError::Record {
            source: RecordError::Missing,
            ..
        })
    ));
}

#[test]
fn settings_checked_before_regions() {
    let world = world();
    let plan = ChunkPlan::square(1, 0, 0).unwrap();
    assert!(matches!(
        save::verify(world.path(), WorldSettings::normal(1), &plan),
        Err(SaveError::Settings { .. })
    ));
    metadata(
        &world.path().join(GENERATION),
        Compound::from([("DataVersion".into(), Tag::Int(5135))]),
    );
    assert!(matches!(verify(world.path()), Err(SaveError::Version(_))));
    assert!(!world.path().join(OVERWORLD).exists());
}

#[test]
fn incomplete_and_inconsistent_chunks_fail_closed() {
    for (key, value, error) in [
        ("xPos", Tag::Int(1), "coordinates"),
        ("status", string("minecraft:noise"), "minecraft:noise"),
        ("DataVersion", Tag::Int(1), "DataVersion"),
        ("sections", Tag::List(TagType::Compound, Vec::new()), "Y=-4"),
    ] {
        let world = world();
        let mut chunk = terrain();
        chunk.root.insert(key.into(), value);
        put(world.path(), &chunk);
        let message = verify(world.path()).unwrap_err().to_string();
        assert!(
            message.contains(error) && message.contains("(-1, -1)"),
            "{message}"
        );
    }
}

#[test]
fn cancel_verification_from_terrain_progress() {
    use crabgen::action::{Cancellation, Error, Progress, Request};
    let dir = world();
    put(dir.path(), &terrain());
    let request = Request::Verify {
        area: crabgen::selection::Selection::centered(
            crabgen::selection::Shape::Square,
            [-1, -1],
            crabgen::selection::Size::Side(1),
        )
        .unwrap(),
        world: dir.path().to_owned(),
        seed: 0,
        dimension: crabgen::profile::Dimension::Overworld,
        preset: crabgen::profile::Preset::Normal,
        structures: true,
    };
    let stop = Cancellation::default();
    let report = request.run(&stop, |event| {
        assert!(matches!(
            event,
            Progress::Verify {
                terrain: 1,
                total: 1
            }
        ));
        stop.cancel();
    });
    assert!(matches!(report, Err(Error::Cancelled)));
}

#[test]
fn cli_checks_saved_preset_before_terrain() {
    let dir = world();
    let root = dir.path();
    put(root, &terrain());
    for preset in ["normal", "large_biomes", "amplified", "superflat"] {
        let settings = WorldSettings {
            preset: preset.parse().unwrap(),
            ..WorldSettings::normal(0)
        };
        let saved = save::fresh::metadata(settings, "Test", [0, 64, 0]).unwrap();
        metadata(&root.join(GENERATION), saved.generation.root);
        let call = |expected: &str| {
            Command::new(env!("CARGO_BIN_EXE_crabgen"))
                .arg("verify")
                .arg(root)
                .args(["1", "-1", "-1", "--seed", "0", "--preset", expected])
                .output()
                .unwrap()
        };
        let result = call(preset);
        assert!(result.status.success(), "{result:?}");
        let other = if preset == "normal" {
            "amplified"
        } else {
            "normal"
        };
        assert_eq!(call(other).status.code(), Some(1));
        assert_eq!(call("unknown").status.code(), Some(2));
    }
}

#[test]
fn verify_uses_selected_dimension_directory_and_section_range() {
    use crabgen::profile::Dimension;
    let dir = world();
    let root = dir.path();
    let fresh = save::fresh::metadata(WorldSettings::normal(0), "Test", [0, 64, 0]).unwrap();
    metadata(&root.join(GENERATION), fresh.generation.root);
    let mut chunk = terrain();
    chunk.root.insert("yPos".into(), Tag::Int(0));
    if let Some(Tag::List(_, sections)) = chunk.root.get_mut("sections") {
        sections.drain(..4);
        sections.truncate(16);
    }
    let call = |dimension: Dimension| {
        Command::new(env!("CARGO_BIN_EXE_crabgen"))
            .arg("verify")
            .arg(root)
            .args([
                "1",
                "-1",
                "-1",
                "--seed",
                "0",
                "--dimension",
                &dimension.to_string(),
            ])
            .output()
            .unwrap()
    };
    for dimension in [Dimension::Nether, Dimension::End] {
        assert_eq!(call(dimension).status.code(), Some(1));
        put(root, &chunk);
        fs::rename(root.join(OVERWORLD), root.join(dimension.directory())).unwrap();
        let result = call(dimension);
        assert!(result.status.success(), "{result:?}");
        assert!(
            String::from_utf8(result.stdout)
                .unwrap()
                .contains(dimension.label())
        );
    }
    put(root, &chunk);
    assert_eq!(call(Dimension::Overworld).status.code(), Some(1));
}
