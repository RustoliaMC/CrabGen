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
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::{placement::pack, templates::Bounds};
use std::collections::BTreeSet;

fn supported(id: &str) -> bool {
    matches!(
        id,
        "minecraft:mineshaft"
            | "minecraft:mineshaft_mesa"
            | "minecraft:trial_chambers"
            | "minecraft:ocean_ruin_warm"
            | "minecraft:ocean_ruin_cold"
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
                // The original controls exercise no unrelated families.
                for row in owners.values() {
                    let saved = row["structures"].as_compound().unwrap();
                    for field in ["starts", "References"] {
                        assert!(
                            saved[field]
                                .as_compound()
                                .unwrap()
                                .keys()
                                .all(|k| supported(k))
                        );
                    }
                }
                halo(&provider, targets, &starts, owners);
            }
            provider.linked(pos, &starts).unwrap().inputs
        });
    }
}

// Extended halos may include monuments and ruined portals. They have
// no terrain adjustment. Check all density samples and terrain fields.
#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_EXTRA_STRUCTURES_263 with six extended controls"]
fn extended_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let dir = input("CRABGEN_EXTRA_STRUCTURES_263");
    for (seed, cases) in [
        (
            12345,
            [
                ("mine", [1029, 1017]),
                ("mesa", [1_695_175, -480_231]),
                ("cold", [1021, 1020]),
            ],
        ),
        (
            0,
            [
                ("rejected", [-480_707, -146_474]),
                ("warm", [-797_358, 645_129]),
                ("cluster", [-142_893, -646_675]),
            ],
        ),
    ] {
        let terrain = overworld(&pack, seed).unwrap();
        let provider = Structures::new(&pack, &terrain).unwrap();
        for (case, target) in cases {
            let starts = generate(&provider, &[target]);
            checks::structures_at(&dir, &pack, &terrain, case, &[target], |owners, pos| {
                halo(&provider, &[target], &starts, owners);
                provider.linked(pos, &starts).unwrap().inputs
            });
        }
    }
}
