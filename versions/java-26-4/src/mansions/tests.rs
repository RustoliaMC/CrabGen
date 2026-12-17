use super::*;
use crabgen_nbt::{Limits, Tag, decode};
use std::{collections::BTreeSet, env, fs};

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MANSIONS from MansionVectors.java"]
fn stock_mansions() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MANSIONS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 524_288,
            ..Limits::default()
        },
    )
    .unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let mut counts = (0, 0, 0);
    let mut templates = BTreeSet::new();
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mansions = Mansions::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        let low = if seed == 12345 { 1000 } else { -24 };
        let mut grid = BTreeSet::new();
        for x in low..low + 48 {
            for z in low..low + 48 {
                if mansions.placement.accepts(seed, [x, z]).unwrap() {
                    grid.insert([x, z]);
                }
            }
        }
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let chunk = ["x", "z"].map(|key| row[key].as_int().unwrap());
            grid.remove(&chunk);
            assert!(mansions.placement.accepts(seed, chunk).unwrap());
            let start = mansions.in_chunk(chunk).unwrap();
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                assert!(start.is_none(), "{chunk:?}");
                counts.1 += 1;
                continue;
            };
            let start = start.unwrap_or_else(|| panic!("missing {chunk:?}"));
            assert_eq!(row["winner"].as_str().unwrap(), start.structure());
            let children = expected["Children"].as_list().unwrap();
            for (i, (actual, want)) in start.children().iter().zip(children).enumerate() {
                assert_eq!(actual, want.as_compound().unwrap(), "{chunk:?} #{i}");
                templates.insert(actual["Template"].as_str().unwrap().to_owned());
            }
            assert_eq!(start.children().len(), children.len(), "{chunk:?}");
            assert_eq!(&start.tag(), expected);
            let bounds = start.bounds();
            assert_eq!(
                row["bounds"],
                Tag::IntArray([bounds.min, bounds.max].concat())
            );
            assert_eq!(
                row["point"],
                Tag::IntArray(vec![
                    chunk[0] * 16 + 7,
                    start.children()[0]["TPY"].as_int().unwrap(),
                    chunk[1] * 16 + 7
                ])
            );
            counts.0 += 1;
            counts.2 += children.len();
        }
        assert!(grid.is_empty(), "extra candidates {grid:?}");
    }
    assert_eq!(counts, (24, 32, 13210));
    assert_eq!(templates.len(), 73);
}
