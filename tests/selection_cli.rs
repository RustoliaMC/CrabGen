//! Read-only CLI planning of explicit and saved shapes.
use crabgen::{
    action::{
        self, Cancellation,
        selection::{Adjustment, Anchor, Request},
    },
    palette::{CELLS, Kind, Palette, State},
    profile::{Dimension, JAVA_26_4, WorldSettings},
    save::{self, fresh},
    selection::{Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{fs, path::Path, process::Command};
use tempfile::{TempDir, tempdir};

fn plan(args: &[&str], code: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg("plan")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    if code == 0 {
        assert_eq!(output.stderr, Vec::<u8>::new());
        String::from_utf8(output.stdout).unwrap()
    } else {
        assert_eq!(output.stdout, Vec::<u8>::new());
        String::from_utf8(output.stderr).unwrap()
    }
}

#[test]
fn named_extents_equivalent_in_block_and_chunk_units() {
    let area = plan(
        &[
            "--shape", "ellipse", "--radii", "5c", "3c", "--center", "-512", "-16",
        ],
        0,
    );
    assert!(area.contains("Shape ellipse\n160 × 96 blocks centered at (-512, -16)"));
    assert!(area.contains("56 chunks in 4 regions"));
    for args in [
        &[
            "--shape", "ellipse", "--width", "160", "--depth", "96", "--center", "-512", "-16",
        ][..],
        &[
            "--shape",
            "ellipse",
            "--corners",
            "-433",
            "31",
            "-592",
            "-64",
        ],
        &[
            "--shape", "ellipse", "--radii", "64", "32", "--expand", "1c", "--center", "-512",
            "-16",
        ],
        &[
            "--shape",
            "ellipse",
            "--radii",
            "96",
            "64",
            "--contract",
            "16b",
            "--center",
            "-512",
            "-16",
        ],
    ] {
        assert_eq!(plan(args, 0), area);
    }
    let expected = plan(&["--shape", "circle", "--side", "10k"], 0);
    for size in [("625c", "--side"), ("5k", "--radius")] {
        assert_eq!(expected, plan(&["--shape", "circle", size.1, size.0], 0));
    }
    let seeded = plan(
        &[
            "160",
            "-512",
            "-16",
            "--shape",
            "star",
            "--seed",
            "0",
            "--dimension",
            "nether",
            "--preset",
            "amplified",
            "--no-structures",
        ],
        0,
    );
    assert!(
        seeded
            .contains("Seed 0    Dimension nether\nOverworld preset amplified    Structures false")
    );
}

#[test]
fn reject_conflicting_or_incomplete_forms() {
    for args in [
        &[][..],
        &["1", "2"],
        &["1", "2", "3", "--center", "4", "5"],
        &["1", "--radius", "1"],
        &["--radius", "1", "--radii", "1", "2"],
        &["--width", "16"],
        &["--depth", "16"],
        &["--radii", "1", "2"],
        &["--side", "2", "--expand", "1", "--contract", "2"],
        &["--side", "32", "--contract", "1c"],
        &["--side", "1.00001k"],
        &["--shape", "unknown", "10"],
        &["--corners", "0", "0", "16", "16", "--center", "8", "8"],
        &["--border"],
        &["--spawn", "16"],
        &["--spawn", "--world", "x"],
        &["--world", "x", "--spawn", "1", "--center", "0", "0"],
        &["--world", "x", "--spawn", "--border"],
        &["--world", "x", "--border", "--side", "1"],
        &["--world", "x", "--seed", "0", "1"],
        &["--world", "x", "--no-structures", "1"],
        &["--world", "x", "--preset", "normal", "1"],
        &["--world", "x", "--game-version", "26.4", "1"],
    ] {
        assert_ne!(plan(args, 2), "");
    }
}

fn write(root: &Path, file: &str, document: &Document) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, encode_gzip(document, Limits::default()).unwrap()).unwrap();
}

fn fixture() -> TempDir {
    let dir = tempdir().unwrap();
    let metadata = fresh::metadata(WorldSettings::normal(123), "Trial", [-8, 65, -8]).unwrap();
    write(dir.path(), save::LEVEL, &metadata.level);
    write(dir.path(), save::GENERATION, &metadata.generation);
    dir
}

fn record(x: i32, status: &str) -> Vec<u8> {
    let section = |kind, id| {
        Palette::new(kind, vec![State::new(id)], vec![0; CELLS])
            .unwrap()
            .encode()
    };
    let blocks = section(Kind::BlockStates, "minecraft:air");
    let biomes = section(Kind::Biomes, "minecraft:plains");
    let sections = JAVA_26_4
        .sections(Dimension::Overworld)
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), blocks.clone()),
                ("biomes".into(), biomes.clone()),
            ]))
        })
        .collect();
    let document = Document {
        name: String::new(),
        root: Compound::from([
            ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
            ("xPos".into(), Tag::Int(x)),
            ("zPos".into(), Tag::Int(-1)),
            ("yPos".into(), Tag::Int(-4)),
            ("status".into(), Tag::String(status.into())),
            ("sections".into(), Tag::List(TagType::Compound, sections)),
        ]),
    };
    encode(&document, Limits::default()).unwrap()
}

#[test]
fn stopped_save_counts_validate_terrain_and_preserve_inputs() {
    let dir = fixture();
    let root = dir.path();
    let folder = root.join(save::OVERWORLD).join("region");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("r.-1.-1.mca");
    let mut writer = RegionWriter::create(&path).unwrap();
    for (x, status) in [
        (-1, "minecraft:full"),
        (-2, "minecraft:terrain"),
        (-8, "custom:unknown"),
    ] {
        writer
            .write(
                ChunkPos::new(x, -1),
                23,
                Compression::Zlib,
                &record(x, status),
            )
            .unwrap();
    }
    writer.finish().unwrap();
    let input = fs::read(&path).unwrap();
    // Neither an unrelated header nor an out-of-selection status is decoded.
    fs::write(folder.join("r.1.1.mca"), b"unrelated region").unwrap();
    let name = root.to_str().unwrap();
    let out = plan(
        &[
            "--world", name, "--spawn", "--side", "32", "--shape", "circle",
        ],
        0,
    );
    assert!(out.contains("32 × 32 blocks centered at (-8, -8)"));
    assert!(out.contains("Seed 123    Dimension overworld"));
    assert!(out.contains("Terrain    Full 1    Partial 1    Missing 7"));
    assert!(
        plan(
            &["--world", name, "--spawn", "--dimension", "nether", "16"],
            1
        )
        .contains("spawn.dimension")
    );
    assert!(
        plan(
            &["--world", name, "--corners", "-128", "-1", "-128", "-1"],
            1
        )
        .contains("custom:unknown")
    );
    assert_eq!(fs::read(path).unwrap(), input);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
}

#[test]
fn per_dimension_border_is_read_only_and_requires_a_stationary_size() {
    let dir = fixture();
    let root = dir.path();
    let options = fresh::Options {
        border: Some(fresh::WorldBorder::new([-512.0, -16.0], 160.0).unwrap()),
        ..fresh::Options::default()
    };
    let (file, mut document) = options.additional_files().unwrap().remove(1);
    assert_eq!(file, fresh::BORDERS[1]);
    write(root, file, &document);
    let name = root.to_str().unwrap();
    let args = ["--world", name, "--border", "--dimension", "nether"];
    let out = plan(&args, 0);
    assert!(out.contains("160 × 160 blocks centered at (-512, -16)"));
    assert!(out.contains("Terrain    Full 0    Partial 0    Missing 100"));
    assert!(
        plan(&["--world", name, "--border", "--dimension", "end"], 0)
            .contains("59999968 × 59999968")
    );
    assert!(!root.join(fresh::BORDERS[2]).exists());
    let Some(Tag::Compound(data)) = document.root.get_mut("data") else {
        panic!("border data")
    };
    data.insert("lerp_time".into(), Tag::Long(5));
    write(root, file, &document);
    assert!(plan(&args, 1).contains("stationary"));
}

#[test]
fn cancelled_plans_do_not_inspect_the_requested_world() {
    let stop = Cancellation::default();
    stop.cancel();
    let job = Request::Existing {
        path: "missing".into(),
        dimension: Dimension::Overworld,
        anchor: Anchor::Spawn {
            shape: Shape::Star,
            size: Size::Radius(5000),
        },
        adjustment: Adjustment::None,
    };
    assert!(matches!(job.run(&stop), Err(action::Error::Cancelled)));
}
