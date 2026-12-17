use super::*;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
fn empty_and_invalid_chunk_queries() {
    let density = beardifier([-1_875_000, 1_874_999], &[]).unwrap();
    assert_eq!(density.sample([-30_000_000, 0, 29_999_999]).to_bits(), 0);
    assert!(matches!(
        beardifier([1_875_000, 0], &[]),
        Err(Error::Chunk(_))
    ));
    assert!(matches!(
        beardifier([0, i32::MIN], &[]),
        Err(Error::Chunk(_))
    ));
}

#[test]
fn aliases_reject_invalid_weights_and_duplicate_mappings() {
    let input = |weight| {
        serde_json::json!({
            "type": "minecraft:random",
            "alias": "group",
            "targets": [{"weight":weight, "data":"destination"}],
        })
    };
    let invalid = serde_json::json!({"pool_aliases":[input(0)]});
    assert!(aliases::Aliases::load(&invalid).is_err());
    let duplicate = serde_json::json!({"pool_aliases":[input(1), input(2)]});
    let choices = aliases::Aliases::load(&duplicate).unwrap();
    assert!(choices.resolve(0, [0; 3]).is_err());
}

fn hashes(start: &Generated) -> Tag {
    let [cx, cz] = start.chunk();
    let mut samples = Vec::new();
    for [dx, dz] in [[0, 0], [-2, 0], [2, 0], [0, -2], [0, 2]] {
        let chunk = [cx + dx, cz + dz];
        let [x0, z0] = chunk.map(|v| v * 16);
        let density = beardifier(chunk, std::slice::from_ref(start)).unwrap();
        let mut hash = 0_i64;
        for x in (x0..x0 + 16).step_by(3) {
            for z in (z0..z0 + 16).step_by(3) {
                for y in (-64..320).step_by(3) {
                    let value = density.sample([x, y, z]).to_bits().cast_signed();
                    hash = hash.wrapping_mul(31).wrapping_add(i64::from(value));
                }
            }
        }
        samples.push(hash);
    }
    Tag::LongArray(samples)
}

fn compare(start: &Generated, expected: &Compound) {
    let name = start.structure();
    let pos = start.chunk();
    let children = expected["Children"].as_list().unwrap();
    for (i, (child, row)) in start.children().iter().zip(children).enumerate() {
        let want = row.as_compound().unwrap();
        for field in [
            "pool_element",
            "PosX",
            "PosY",
            "PosZ",
            "rotation",
            "BB",
            "ground_level_delta",
        ] {
            assert_eq!(child[field], want[field], "{name} {pos:?} #{i}, {field}");
        }
    }
    assert_eq!(start.children().len(), children.len(), "{name} {pos:?}");
    for (i, (child, row)) in start.children().iter().zip(children).enumerate() {
        assert_eq!(child, row.as_compound().unwrap(), "{name} {pos:?} #{i}");
    }
    assert_eq!(&start.tag(), expected);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_JIGSAW from JigsawVectors.java"]
fn stock_jigsaws() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_JIGSAW").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let jigsaws = Jigsaws::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        let low = if seed == 12345 { 1000 } else { -24 };
        let mut grid = std::collections::BTreeSet::new();
        for x in low..low + 48 {
            for z in low..low + 48 {
                for set in &jigsaws.sets {
                    if set.placement.accepts(seed, [x, z]).unwrap() {
                        grid.insert(([x, z], set.placement.id()));
                    }
                }
            }
        }
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let at = ["x", "z"].map(|k| row[k].as_int().unwrap());
            let set = jigsaws
                .sets
                .iter()
                .find(|s| Some(s.placement.id()) == row["set"].as_str())
                .unwrap();
            assert!(set.placement.accepts(seed, at).unwrap());
            grid.remove(&(at, set.placement.id()));
            let result = jigsaws.select(set, at).unwrap();
            counts.0 += 1;
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                assert!(result.is_none(), "{seed} {at:?}");
                continue;
            };
            let (point, start) = result.unwrap_or_else(|| panic!("missing {seed} {at:?}"));
            assert_eq!(row["winner"].as_str().unwrap(), start.structure());
            assert_eq!(row["point"], Tag::IntArray(point.to_vec()), "{at:?}");
            compare(&start, expected);
            let Bounds { min, max } = start.bounds();
            assert_eq!(row["bounds"], Tag::IntArray([min, max].concat()), "{at:?}");
            assert_eq!(row["beard"], hashes(&start), "{at:?}");
            counts.1 += 1;
            counts.2 += start.children().len();
        }
        assert!(grid.is_empty(), "extra candidates {grid:?}");
    }
    assert_eq!(counts, (39, 18, 2382));
}
