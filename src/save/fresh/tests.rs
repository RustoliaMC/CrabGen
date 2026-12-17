mod options;

use super::*;
use crate::profile::Preset;
use crate::save::{GENERATION, LEVEL, inspect};
use crabgen_nbt::{Limits, encode_gzip};
use std::{fs, path::Path};

fn nested<'a>(fields: &'a Compound, key: &str) -> &'a Compound {
    fields[key].as_compound().unwrap()
}

#[test]
fn two_files_round_trip_with_signed_seeds_and_both_structure_settings() {
    for preset in [
        Preset::Normal,
        Preset::LargeBiomes,
        Preset::Amplified,
        Preset::Superflat,
    ] {
        for seed in [i64::MIN, 0, i64::MAX] {
            for structures in [true, false] {
                let settings = WorldSettings {
                    preset,
                    structures,
                    ..WorldSettings::normal(seed)
                };
                let make = || metadata(settings, "Crab 🦀", [-15, 70, 31]).unwrap();
                let first = make();
                let second = make();
                let temp = tempfile::tempdir().unwrap();
                for (path, original, repeated) in [
                    (LEVEL, &first.level, &second.level),
                    (GENERATION, &first.generation, &second.generation),
                ] {
                    assert_eq!(original.name, "");
                    let bytes = encode_gzip(original, Limits::default()).unwrap();
                    assert_eq!(bytes, encode_gzip(repeated, Limits::default()).unwrap());
                    let file = temp.path().join(path);
                    fs::create_dir_all(file.parent().unwrap()).unwrap();
                    fs::write(file, bytes).unwrap();
                }
                let read = inspect(temp.path()).unwrap();
                assert_eq!(read.settings, settings);
                assert_eq!(read.level, first.level);
                assert_eq!(read.generation, first.generation);
            }
        }
    }
}

#[test]
fn initialized_spawn_and_never_played_metadata_match_the_26_4_schema() {
    let world = metadata(WorldSettings::normal(7), "My level", [-33, 85, 12]).unwrap();
    let data = nested(&world.level.root, "Data");
    assert_eq!(data["LevelName"], text("My level"));
    assert_eq!(data["version"], Tag::Int(19_133));
    assert_eq!(
        data["version_history"],
        Tag::List(TagType::Int, vec![Tag::Int(5136)])
    );
    assert_eq!(data["GameType"], Tag::Int(0));
    assert_eq!(data["Time"], Tag::Long(0));
    assert_eq!(data["LastPlayed"], Tag::Long(0));
    assert_eq!(data["initialized"], Tag::Byte(1));
    assert_eq!(
        nested(data, "difficulty_settings")["difficulty"],
        text("easy")
    );
    let spawn = nested(data, "spawn");
    assert_eq!(spawn["pos"], Tag::IntArray(vec![-33, 85, 12]));
    assert_eq!(spawn["dimension"], text("minecraft:overworld"));
    assert_eq!(spawn["yaw"], Tag::Float(0.0));
    assert_eq!(spawn["pitch"], Tag::Float(0.0));
}

#[test]
fn normal_world_includes_all_dimension_definitions() {
    let world = metadata(WorldSettings::normal(0), "Test", [0; 3]).unwrap();
    let data = nested(&world.generation.root, "data");
    assert_eq!(data["bonus_chest"], Tag::Byte(0));
    let dimensions = nested(data, "dimensions");
    assert_eq!(dimensions.len(), 3);
    for (id, settings) in [
        ("minecraft:overworld", "minecraft:overworld"),
        ("minecraft:the_nether", "minecraft:nether"),
        ("minecraft:the_end", "minecraft:end"),
    ] {
        let dimension = nested(dimensions, id);
        assert_eq!(dimension["type"], text(id));
        let generator = nested(dimension, "generator");
        assert_eq!(generator["type"], text("minecraft:noise"));
        assert_eq!(generator["settings"], text(settings));
        let biomes = nested(generator, "biome_source");
        if id == "minecraft:the_end" {
            assert_eq!(biomes["type"], text("minecraft:the_end"));
            assert!(!biomes.contains_key("preset"));
        } else {
            assert_eq!(biomes["type"], text("minecraft:multi_noise"));
            assert_eq!(biomes["preset"], text(settings));
        }
    }
}

#[test]
fn names_respect_java_modified_utf8_byte_limit() {
    let build = |name| metadata(WorldSettings::normal(1), name, [0; 3]);
    let exact = format!("{}\0x", "🦀".repeat(10_922));
    let valid = build(&exact).unwrap();
    encode_gzip(&valid.level, Limits::default()).unwrap();
    for bad in ["", " \t", &format!("{exact}x"), &"a".repeat(65_536)] {
        assert_eq!(build(bad).unwrap_err(), Error::InvalidName);
    }
}

#[test]
fn rejects_out_of_bounds_spawn() {
    let settings = WorldSettings::normal(-1);
    for pos in [
        [-29_999_984, -64, 29_999_983],
        [29_999_983, 319, -29_999_984],
    ] {
        metadata(settings, "Test", pos).unwrap();
    }
    for pos in [
        [0, -65, 0],
        [0, 320, 0],
        [0, i32::MIN, 0],
        [0, i32::MAX, 0],
        [-29_999_985, 0, 0],
        [0, 0, 29_999_984],
    ] {
        assert_eq!(
            metadata(settings, "Test", pos).unwrap_err(),
            Error::InvalidSpawn(pos)
        );
    }
}

#[test]
#[ignore = "requires the stopped stock 26.4 pilot under test/runs/pilot"]
fn matches_frozen_pilot_except_for_server_history_and_elapsed_time() {
    let pilot = inspect(Path::new("test/runs/pilot/02-frozen/world")).unwrap();
    let fresh = metadata(WorldSettings::normal(12_345), "world", [96, 146, -32]).unwrap();
    assert_eq!(fresh.generation, pilot.generation);
    assert_eq!(fresh.level.name, pilot.level.name);
    assert_eq!(fresh.level.root.len(), pilot.level.root.len());
    let original = nested(&pilot.level.root, "Data");
    let generated = nested(&fresh.level.root, "Data");
    assert_eq!(original.len(), generated.len());
    for (key, expected) in original {
        let actual = &generated[key];
        match key.as_str() {
            "LastPlayed" | "Time" => {
                assert!(expected.as_long().unwrap() > 0);
                assert_eq!(*actual, Tag::Long(0));
            }
            "ServerBrands" => {
                assert_eq!(*expected, Tag::List(TagType::String, vec![text("vanilla")]));
                assert_eq!(*actual, Tag::List(TagType::String, Vec::new()));
            }
            _ => assert_eq!(actual, expected, "level.dat Data.{key}"),
        }
    }
}
