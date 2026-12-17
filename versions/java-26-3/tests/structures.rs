//! Fresh selected families against the stock Java 26.3 owner and reference halo.

#![cfg(test)]

#[path = "../../../test/vanilla/live263_compare.rs"]
mod checks;
#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;

use checks::{Owners, input, position, rows};
use crabgen_data::DataPack;
use crabgen_java_26_3::{
    overworld,
    structures::{Error, Start, Structures},
};
use crabgen_nbt::{Compound, Limits, Tag, decode};
use crabgen_worldgen::{placement::pack, templates::Bounds};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

fn supported(id: &str) -> bool {
    matches!(
        id,
        "minecraft:mineshaft" | "minecraft:mineshaft_mesa" | "minecraft:trial_chambers"
    )
}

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

fn generate(provider: &Structures<'_>, targets: &[[i32; 2]]) -> Vec<Start> {
    let mut starts = Vec::new();
    for pos in area(targets, 9) {
        starts.extend(provider.in_chunk(pos).unwrap());
    }
    starts
}

fn filter(input: &Compound) -> Compound {
    input
        .iter()
        .filter(|(name, _)| supported(name))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn compare_owner(pos: [i32; 2], expected: &Compound, starts: &[Start]) {
    let mut tags = Compound::new();
    let mut bounds = Compound::new();
    for start in starts.iter().filter(|s| s.chunk() == pos) {
        let Bounds { min, max } = start.bounds();
        let id = start.id();
        bounds.insert(id.into(), Tag::IntArray([min, max].concat()));
        assert!(tags.insert(id.into(), Tag::Compound(start.tag())).is_none());
    }
    let saved = expected["structures"].as_compound().unwrap();
    let wanted = filter(saved["starts"].as_compound().unwrap());
    assert_eq!(
        tags.keys().collect::<Vec<_>>(),
        wanted.keys().collect::<Vec<_>>(),
        "starts {pos:?}"
    );
    assert_eq!(
        bounds,
        filter(expected["bounds"].as_compound().unwrap()),
        "bounds {pos:?}"
    );
    for (id, tag) in tags {
        let actual = tag.as_compound().unwrap();
        let expected = wanted[&id].as_compound().unwrap();
        for (i, (a, b)) in rows(actual, "Children")
            .zip(rows(expected, "Children"))
            .enumerate()
        {
            assert_eq!(a, b, "{pos:?} {id} child {i}");
        }
        assert_eq!(actual, expected, "{pos:?} {id}");
    }
}

fn compare_links(provider: &Structures<'_>, pos: [i32; 2], expected: &Compound, starts: &[Start]) {
    let saved = expected["structures"].as_compound().unwrap();
    let actual = provider.linked(pos, starts).unwrap().references;
    let references = actual
        .iter()
        .map(|(&id, v)| (id.into(), Tag::LongArray(v.clone())))
        .collect::<Compound>();
    assert_eq!(
        references,
        filter(saved["References"].as_compound().unwrap()),
        "references {pos:?}"
    );
    for (&id, values) in &actual {
        let wanted = rows(expected, "traversal")
            .filter(|r| r["id"].as_str() == Some(id))
            .map(|r| pack(position(r)))
            .collect::<Vec<_>>();
        assert_eq!(*values, wanted, "{pos:?} {id}");
    }
}

fn halo(provider: &Structures<'_>, targets: &[[i32; 2]], starts: &[Start], owners: &Owners<'_>) {
    let linked = area(targets, 1);
    assert_eq!(
        owners.keys().copied().collect::<BTreeSet<_>>(),
        area(targets, 9)
    );
    for (&pos, row) in owners {
        compare_owner(pos, row, starts);
        assert_eq!(row.contains_key("traversal"), linked.contains(&pos));
        if linked.contains(&pos) {
            compare_links(provider, pos, row, starts);
        }
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_STRUCTURES_263 with pilot, negative and trial"]
fn fresh_structure_halos_and_terrain() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let cases = [
        ("pilot", 12345, &[[1024, 1024]][..]),
        ("negative", 0, &[[-1, -1]][..]),
        ("trial", 12345, &[[1022, 1029], [1022, 1030]][..]),
    ];
    for (case, seed, targets) in cases {
        let terrain = overworld(&pack, seed).unwrap();
        let provider = Structures::new(&pack, &terrain).unwrap();
        let starts = generate(&provider, targets);
        assert!(matches!(
            provider.in_chunk([i32::MAX, 0]),
            Err(Error::Chunk(_))
        ));
        assert!(matches!(
            provider.linked([0, i32::MIN], &starts),
            Err(Error::Chunk(_))
        ));
        checks::structures(&pack, &terrain, case, targets, |owners, pos| {
            if pos == targets[0] {
                halo(&provider, targets, &starts, owners);
            }
            provider.linked(pos, &starts).unwrap().inputs
        });
    }
}

// Extended halos can contain unrelated terrain-affecting structures.
// Only the selected families' owners and links are asserted here.
fn extra(provider: &Structures<'_>, case: &str, seed: i64, target: [i32; 2]) {
    let starts = generate(provider, &[target]);
    let path = input("CRABGEN_EXTRA_STRUCTURES_263").join(format!("{case}.structures.nbt"));
    let limits = Limits::default();
    assert!(path.metadata().unwrap().len() <= u64::try_from(limits.max_bytes).unwrap());
    let root = decode(&fs::read(path).unwrap(), limits).unwrap().root;
    assert_eq!(root["DataVersion"].as_int(), Some(5023));
    assert_eq!(root["seed"].as_long(), Some(seed));
    let owners = rows(&root, "owners")
        .map(|row| (position(row), row))
        .collect::<BTreeMap<_, _>>();
    halo(provider, &[target], &starts, &owners);
    let mut counts = BTreeMap::new();
    for start in &starts {
        *counts.entry(start.id()).or_insert(0_usize) += 1;
    }
    eprintln!("{case} {target:?} {counts:?}");
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_EXTRA_STRUCTURES_263 with mine, mesa and rejected"]
fn extended_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    for seed in [12345, 0] {
        let terrain = overworld(&pack, seed).unwrap();
        let provider = Structures::new(&pack, &terrain).unwrap();
        if seed == 12345 {
            extra(&provider, "mine", seed, [1029, 1017]);
            extra(&provider, "mesa", seed, [1_695_175, -480_231]);
        } else {
            extra(&provider, "rejected", seed, [-480_707, -146_474]);
        }
    }
}
