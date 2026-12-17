//! Compare fresh 26.3 trial chamber ownership, links, geometry and terrain.

#![cfg(test)]

#[path = "../../../test/vanilla/live263_compare.rs"]
mod checks;
#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;

use checks::{Owners, array, input, position, rows};
use crabgen_data::DataPack;
use crabgen_java_26_3::{
    overworld,
    trial::{Error, ID, Start, TrialChambers},
};
use crabgen_nbt::Tag;
use crabgen_worldgen::{placement::pack, templates::Bounds};
use std::collections::BTreeSet;

fn area(targets: &[[i32; 2]], radius: i32) -> BTreeSet<[i32; 2]> {
    let mut chunks = BTreeSet::new();
    for &[x, z] in targets {
        for cx in x - radius..=x + radius {
            for cz in z - radius..=z + radius {
                chunks.insert([cx, cz]);
            }
        }
    }
    chunks
}

fn compare_starts(owners: &Owners<'_>, starts: &[Start]) {
    let mut count = 0;
    for (&chunk, row) in owners {
        let saved = row["structures"].as_compound().unwrap()["starts"]
            .as_compound()
            .unwrap();
        let actual = starts.iter().find(|s| s.chunk() == chunk);
        let Some(tag) = saved.get(ID) else {
            assert!(actual.is_none(), "unexpected trial at {chunk:?}");
            continue;
        };
        let start = actual.unwrap_or_else(|| panic!("missing trial at {chunk:?}"));
        let Bounds { min, max } = start.bounds();
        let bounds: [i32; 6] = array(row["bounds"].as_compound().unwrap(), ID);
        assert_eq!([min, max].concat(), bounds);
        let root = tag.as_compound().unwrap();
        let generated = start.tag();
        let pieces = rows(root, "Children");
        let mut joints = 0;
        for (i, (piece, want)) in rows(&generated, "Children").zip(pieces).enumerate() {
            assert_eq!(piece, want, "{chunk:?} child {i}");
            joints += rows(piece, "junctions").count();
        }
        assert_eq!(rows(&generated, "Children").count(), 256);
        assert_eq!(joints, 510);
        assert_eq!(&generated, root, "owner {chunk:?}");
        count += 1;
    }
    assert_eq!(count, starts.len());
}

fn compare_links(
    trials: &TrialChambers<'_>,
    owners: &Owners<'_>,
    starts: &[Start],
    linked: &BTreeSet<[i32; 2]>,
) {
    for (&at, row) in owners {
        assert_eq!(row.contains_key("traversal"), linked.contains(&at));
        if !linked.contains(&at) {
            continue;
        }
        let links = trials.linked(at, starts).unwrap();
        let expected = row["structures"].as_compound().unwrap()["References"]
            .as_compound()
            .unwrap();
        let reference = expected.get(ID);
        if links.references.is_empty() {
            assert!(reference.is_none(), "missing reference at {at:?}");
        } else {
            assert_eq!(
                reference,
                Some(&Tag::LongArray(links.references.clone())),
                "{at:?}"
            );
        }
        let traversal = rows(row, "traversal")
            .filter(|r| r["id"].as_str() == Some(ID))
            .map(|r| pack(position(r)))
            .collect::<Vec<_>>();
        assert_eq!(links.references, traversal, "{at:?}");
    }
}

fn compare(pack: &DataPack, case: &str, seed: i64, targets: &[[i32; 2]]) {
    let terrain = overworld(pack, seed).unwrap();
    let trials = TrialChambers::new(pack, &terrain).unwrap();
    assert!(matches!(
        trials.in_chunk([i32::MAX, 0]),
        Err(Error::Chunk(_))
    ));
    assert!(matches!(
        trials.linked([0, -1_875_001], &[]),
        Err(Error::Chunk(_))
    ));
    let positions = area(targets, 9);
    let linked = area(targets, 1);
    // All inputs are fresh before the fixture is opened. The comparison
    // reads Java owners only as expected outputs.
    let starts = positions
        .iter()
        .filter_map(|&pos| trials.in_chunk(pos).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(starts.len(), usize::from(case != "negative"));
    checks::structures(pack, &terrain, case, targets, |owners, pos| {
        if pos == targets[0] {
            assert_eq!(owners.keys().copied().collect::<BTreeSet<_>>(), positions);
            compare_starts(owners, &starts);
            compare_links(&trials, owners, &starts, &linked);
        }
        trials.linked(pos, &starts).unwrap().inputs
    });
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_STRUCTURES_263 with pilot, negative and trial"]
fn fresh_trial_links_density_and_terrain() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    compare(&pack, "pilot", 12345, &[[1024, 1024]]);
    compare(&pack, "negative", 0, &[[-1, -1]]);
    compare(&pack, "trial", 12345, &[[1022, 1029], [1022, 1030]]);
}
