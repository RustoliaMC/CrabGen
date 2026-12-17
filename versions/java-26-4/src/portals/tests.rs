use super::*;
use crabgen_nbt::{Limits, Tag, decode};
use std::{env, fs};

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_PORTALS from PortalVectors.java"]
fn stock_portals() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_PORTALS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let mut counts = (0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let portals = Portals::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        let low = if seed == 12345 { 1000 } else { -24 };
        let mut grid = std::collections::BTreeSet::new();
        for x in low..low + 48 {
            for z in low..low + 48 {
                if portals.placement.accepts(seed, [x, z]).unwrap() {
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
            assert!(portals.placement.accepts(seed, chunk).unwrap());
            let actual = portals.in_chunk(chunk).unwrap();
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                assert!(actual.is_none());
                counts.1 += 1;
                continue;
            };
            let start = actual.unwrap_or_else(|| panic!("missing {seed} {chunk:?}"));
            assert_eq!(
                row["winner"].as_str().unwrap(),
                start.structure(),
                "{seed} {chunk:?}"
            );
            assert_eq!(&start.tag(), expected, "{seed} {chunk:?}");
            let bounds = start.bounds();
            assert_eq!(
                row["bounds"],
                Tag::IntArray([bounds.min, bounds.max].concat())
            );
            assert_eq!(
                row["point"],
                Tag::IntArray(vec![chunk[0] * 16, bounds.min[1], chunk[1] * 16])
            );
            counts.0 += 1;
        }
        assert!(grid.is_empty(), "extra candidates {grid:?}");
    }
    assert_eq!(counts, (45, 1));
}
