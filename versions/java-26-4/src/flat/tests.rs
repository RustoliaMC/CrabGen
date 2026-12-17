use super::*;
use crate::heightmaps::{Kind, Rules};
use crate::placement::Placements;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
fn metadata_rejects_other_flat_presets() {
    let mut input = generator();
    assert!(matches_generator(&input));
    let Some(Tag::Compound(settings)) = input.get_mut("settings") else {
        panic!("missing settings");
    };
    settings.insert(
        "structure_overrides".into(),
        Tag::String("minecraft:villages".into()),
    );
    assert!(!matches_generator(&input));
    let mut absent = generator();
    absent.remove("settings");
    assert!(!matches_generator(&absent));
}

#[test]
fn validates_chunk_range_without_overflow() {
    validate([-1_875_000, 1_874_999]).unwrap();
    for chunk in [[-1_875_001, 0], [0, 1_875_000], [i32::MIN, i32::MAX]] {
        assert!(matches!(validate(chunk), Err(Error::Chunk(_))));
    }
}

fn coords(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|key| row[key].as_int().unwrap())
}

fn check_terrain(flat: Flat, rules: &Rules, row: &Compound) {
    let chunk = flat.generate_terrain(coords(row)).unwrap();
    assert_eq!(chunk.position, coords(row));
    assert_eq!(chunk.blocks.len(), VOLUME);
    assert_eq!(chunk.biomes, vec![flat.biome(); VOLUME]);
    assert_eq!(chunk.updates, vec![false; VOLUME]);
    let Tag::IntArray(layers) = &row["layers"] else {
        panic!("missing layers")
    };
    assert_eq!(layers.len(), 384);
    for (dy, &id) in layers.iter().enumerate() {
        let state = StateId::new(u16::try_from(id).unwrap());
        let y = i32::try_from(dy).unwrap() - 64;
        assert_eq!(flat.block(y), Some(state));
        assert_eq!(&chunk.blocks[dy * 256..(dy + 1) * 256], &[state; 256]);
    }
    for y in [i32::MIN, -65, 320, i32::MAX] {
        assert_eq!(flat.block(y), None);
    }
    let maps = rules.compute(&chunk.blocks).unwrap();
    for kind in Kind::ALL {
        assert_eq!(row[kind.key()], Tag::Int(SURFACE));
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(maps.get(kind).first_available(x, z), Some(SURFACE));
            }
        }
    }
    for key in ["WORLD_SURFACE_WG", "OCEAN_FLOOR_WG"] {
        assert_eq!(row[key], Tag::Int(SURFACE));
    }
}

fn check_starts(source: &Structures<'_>, row: &Compound) -> (usize, usize) {
    let ids = row["sets"]
        .as_list()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, STRUCTURE_SETS);
    let rings = source.positions();
    assert_eq!(rings.len(), 128);
    assert_eq!(row["rings"], Tag::IntArray(rings.concat()));
    let mut pieces = (0, 0);
    for input in row["starts"].as_list().unwrap() {
        let input = input.as_compound().unwrap();
        let at = coords(input);
        let starts = source.in_chunk(at).unwrap();
        let expected = input["tag"].as_compound().unwrap();
        let children = expected["Children"].as_list().unwrap();
        let name = match input["set"].as_str() {
            Some("minecraft:strongholds") => {
                pieces.0 += children.len();
                "minecraft:stronghold"
            }
            Some("minecraft:villages") => {
                pieces.1 += children.len();
                "minecraft:village_plains"
            }
            _ => panic!("unexpected structure set"),
        };
        let start = starts.iter().find(|s| s.structure() == name).unwrap();
        let bounds = start.bounds();
        assert_eq!(
            input["bounds"],
            Tag::IntArray([bounds.min, bounds.max].concat()),
            "{at:?}"
        );
        for (i, (actual, want)) in start.children().iter().zip(children).enumerate() {
            assert_eq!(actual, want.as_compound().unwrap(), "{at:?} piece #{i}");
        }
        assert_eq!(start.children().len(), children.len(), "{at:?}");
        assert_eq!(&start.tag(), expected);
    }
    pieces
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_FLAT from FlatVectors.java"]
fn stock_flat() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let rules = Rules::load(&data, &registry).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_FLAT").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let root = &doc.root;
    assert_eq!(root["generator"], Tag::Compound(generator()));
    assert!(matches_generator(root["generator"].as_compound().unwrap()));
    for (field, value) in [
        ("minY", -64),
        ("height", 384),
        ("generatorMinY", GENERATOR_MIN_Y),
        ("depth", 384),
        ("seaLevel", SEA_LEVEL),
        ("spawnHeight", SURFACE),
    ] {
        assert_eq!(root[field], Tag::Int(value));
    }
    let mut chunks = 0;
    let placements = Placements::overworld(&data).unwrap();
    let mut totals = (0, 0);
    for row in root["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let seed = row["seed"].as_long().unwrap();
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let flat = Flat::overworld(&data, &registry, &biomes).unwrap();
        let structures =
            Structures::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        let (strongholds, villages) = check_starts(&structures, row);
        totals.0 += strongholds;
        totals.1 += villages;
        assert_eq!(biomes.name(flat.biome()), Some(BIOME));
        assert_eq!(root["biome"].as_str(), Some(BIOME));
        for input in row["chunks"].as_list().unwrap() {
            check_terrain(flat, &rules, input.as_compound().unwrap());
            chunks += 1;
        }
    }
    assert_eq!(chunks, 6);
    assert_eq!(totals, (1320, 1685));
}
