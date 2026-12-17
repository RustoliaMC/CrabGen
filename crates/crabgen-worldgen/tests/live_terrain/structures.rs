//! Replay captured 26.3 owners and links, before Rust start generation.

use super::{
    DataPack, Terrain,
    checks::{self, Owners, adaptation, array, input, position, rows},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::beardifier::Inputs;
use std::collections::BTreeMap;

fn add_start(pack: &DataPack, inputs: &mut Inputs, name: &str, start: &Compound) {
    let config = pack.worldgen("structure", name).unwrap();
    let Some(rule) = config["terrain_adaptation"].as_str() else {
        return;
    };
    let adjustment = adaptation(rule);
    for child in rows(start, "Children") {
        let [x, y, z, x1, y1, z1] = array(child, "BB");
        let Some(mut piece) = inputs.piece([x, y, z], [x1, y1, z1]).unwrap() else {
            continue;
        };
        if config["type"] == "minecraft:stronghold" {
            piece.rigid(adjustment, 0);
            continue;
        }
        assert_eq!(config["type"], "minecraft:jigsaw");
        let element = child["pool_element"].as_compound().unwrap();
        match element["projection"].as_str().unwrap() {
            "rigid" => piece.rigid(adjustment, child["ground_level_delta"].as_int().unwrap()),
            "terrain_matching" => (),
            other => panic!("Unexpected projection {other}"),
        }
        for joint in rows(child, "junctions") {
            piece.junction(
                ["source_x", "source_ground_y", "source_z"].map(|key| joint[key].as_int().unwrap()),
            );
        }
    }
}

fn linked(pack: &DataPack, owners: &Owners<'_>, target: [i32; 2]) -> Inputs {
    let mut result = Inputs::new(target).unwrap();
    let row = owners[&target];
    let packed = row["structures"].as_compound().unwrap();
    let mut pending = BTreeMap::new();
    for (name, array) in packed["References"].as_compound().unwrap() {
        let Tag::LongArray(links) = array else {
            panic!("Expected {name} references")
        };
        pending.insert(name.as_str(), links.iter());
    }
    // The NBT compound sorts names. The manager records the cross-type order.
    for link in rows(row, "traversal") {
        let name = link["id"].as_str().unwrap();
        let at @ [x, z] = position(link);
        let expected = (i64::from(z) << 32) | i64::from(x.cast_unsigned());
        assert_eq!(pending.get_mut(name).unwrap().next(), Some(&expected));
        let owner = owners[&at]["structures"].as_compound().unwrap();
        let start = owner["starts"].as_compound().unwrap()[name]
            .as_compound()
            .unwrap();
        assert_eq!(start["id"].as_str(), Some(name));
        assert_eq!(start["ChunkX"].as_int(), Some(x));
        assert_eq!(start["ChunkZ"].as_int(), Some(z));
        add_start(pack, &mut result, name, start);
    }
    assert!(pending.values().all(|links| links.len() == 0));
    result
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_STRUCTURES_263 with pilot, negative and trial"]
fn captured_links_density_and_terrain() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let controls = [
        ("pilot", 12345, &[[1024, 1024]][..]),
        ("negative", 0, &[[-1, -1]][..]),
        ("trial", 12345, &[[1022, 1029], [1022, 1030]][..]),
    ];
    for (case, seed, targets) in controls {
        let source = Terrain::overworld(&pack, seed).unwrap();
        checks::structures(&pack, &source, case, targets, |owners, pos| {
            linked(&pack, owners, pos)
        });
    }
}
