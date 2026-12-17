use super::*;
use crate::templates::Bounds;
use crabgen_nbt::{Limits, Tag, decode};
use std::{env, fs};

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MINESHAFTS from MineshaftVectors.java"]
fn stock_mineshafts() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MINESHAFTS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let mut counts = (0, 0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mines = Mineshafts::overworld(&data, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let chunk = ["x", "z"].map(|key| row[key].as_int().unwrap());
            let result = mines.select(chunk).unwrap();
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                assert!(result.is_none(), "{seed} {chunk:?}");
                counts.2 += 1;
                continue;
            };
            let (point, start) = result.unwrap_or_else(|| panic!("missing {seed} {chunk:?}"));
            let name = row["winner"].as_str().unwrap();
            assert_eq!(name, start.structure(), "{seed} {chunk:?}");
            assert_eq!(
                row["point"],
                Tag::IntArray(point.to_vec()),
                "{seed} {chunk:?}"
            );
            let children = expected["Children"].as_list().unwrap();
            assert_eq!(start.children().len(), children.len(), "{seed} {chunk:?}");
            for (i, (actual, want)) in start.children().iter().zip(children).enumerate() {
                assert_eq!(actual, want.as_compound().unwrap(), "{seed} {chunk:?} {i}");
            }
            let Bounds { min, max } = start.bounds();
            assert_eq!(row["bounds"], Tag::IntArray([min, max].concat()));
            assert_eq!(&start.tag(), expected);
            counts.3 += children.len();
            if name == "minecraft:mineshaft_mesa" {
                counts.1 += 1;
            } else {
                counts.0 += 1;
            }
        }
    }
    assert_eq!(counts, (20, 16, 8, 4714));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MINE_REFERENCES from frozen pilot saves"]
fn frozen_references() {
    use crate::pieces::structures;
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let refs = fs::read_to_string(env::var_os("CRABGEN_MINE_REFERENCES").unwrap()).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let mut rows = refs.lines();
    for (seed, low, total, links) in [(12345, 1008, 11, 311), (0, -16, 8, 331)] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mines = Mineshafts::overworld(&data, seed, &biomes, &placements).unwrap();
        let mut starts = Vec::new();
        for x in low - 8..low + 40 {
            for z in low - 8..low + 40 {
                if let Some(start) = mines.in_chunk([x, z]).unwrap() {
                    assert_eq!(start.structure(), "minecraft:mineshaft");
                    starts.push(start);
                }
            }
        }
        assert_eq!(starts.len(), total);
        let mut count = 0;
        for x in low..low + 32 {
            for z in low..low + 32 {
                let mut values = rows.next().unwrap().split_whitespace();
                assert_eq!(values.next().unwrap().parse::<i64>().unwrap(), seed);
                assert_eq!(values.next().unwrap().parse::<i32>().unwrap(), x);
                assert_eq!(values.next().unwrap().parse::<i32>().unwrap(), z);
                let entries: Vec<i64> = values.map(|v| v.parse().unwrap()).collect();
                count += entries.len();
                let expected = (!entries.is_empty()).then_some(Tag::LongArray(entries));
                let data = structures([x, z], &starts).unwrap();
                let actual = data["References"].as_compound().unwrap();
                assert_eq!(
                    actual.get("minecraft:mineshaft"),
                    expected.as_ref(),
                    "{seed} {x} {z}"
                );
            }
        }
        assert_eq!(count, links);
    }
    assert!(rows.next().is_none());
}
