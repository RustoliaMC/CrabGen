//! Fresh normal Overworld starts against the stock Java 26.3 owner and reference halo.

#![cfg(test)]

#[path = "../../../test/vanilla/live263_compare.rs"]
mod checks;
#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;

use checks::{Owners, input, position, rows};
use crabgen_data::DataPack;
use crabgen_java_26_3::{
    overworld,
    structures::{Error, Linked, SUPPORTED_SETS, Start, Structures},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::{placement::pack, starts, templates::Bounds};
use std::collections::BTreeSet;

fn affecting(id: &str) -> bool {
    id.starts_with("minecraft:village_")
        || id.starts_with("minecraft:abandoned_camp_")
        || matches!(
            id,
            "minecraft:ancient_city"
                | "minecraft:stronghold"
                | "minecraft:trial_chambers"
                | "minecraft:trail_ruins"
                | "minecraft:pillager_outpost"
        )
}

#[test]
fn compiled_structure_tables_are_owned_and_thread_safe() {
    fn require_owned<T: Send + Sync + 'static>() {}
    require_owned::<Structures>();
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 for alternate noise presets"]
fn normal_structure_profile_rejects_other_noise_presets() {
    use crabgen_worldgen::{density::NoisePreset, terrain::Terrain};

    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    for preset in [NoisePreset::LargeBiomes, NoisePreset::Amplified] {
        let terrain = Terrain::with_preset(&pack, 12345, preset).unwrap();
        assert!(matches!(
            Structures::new(&pack, &terrain),
            Err(Error::Profile)
        ));
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 for an owned concurrent structure query"]
fn detached_queries_share_the_compiled_climate_graph() {
    use std::sync::{Arc, Barrier};

    let provider = {
        let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
        let terrain = overworld(&pack, 12345).unwrap();
        let biomes = terrain.biomes().clone();
        assert!(std::ptr::eq(biomes.router(), terrain.biomes().router()));
        Arc::new(Structures::new(&pack, &terrain).unwrap())
    };
    // Both the cache binding and Terrain have dropped. Query in opposing
    // orders with separate cursors, racing the same lazy ring search.
    let ready = Arc::new(Barrier::new(2));
    let query = move |reverse: bool| {
        ready.wait();
        let mut positions = [[-105, 124], [1007, 1045], [1022, 1029], [1029, 1017]];
        if reverse {
            positions[1..].reverse();
        }
        let mut tags = positions.map(|pos| {
            let starts = provider.in_chunk(pos).unwrap();
            assert!(!starts.is_empty(), "{pos:?}");
            starts.into_iter().map(|s| s.tag()).collect::<Vec<_>>()
        });
        if reverse {
            tags[1..].reverse();
        }
        tags
    };
    let other = query.clone();
    let worker = std::thread::spawn(move || other(true));
    let here = query(false);
    assert_eq!(here, worker.join().unwrap());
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

fn generate(provider: &Structures, targets: &[[i32; 2]]) -> Vec<Start> {
    let mut starts = Vec::new();
    for pos in area(targets, 9) {
        starts.extend(provider.in_chunk(pos).unwrap());
    }
    starts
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
    let wanted = saved["starts"].as_compound().unwrap();
    assert_eq!(
        tags.keys().collect::<Vec<_>>(),
        wanted.keys().collect::<Vec<_>>(),
        "starts {pos:?}"
    );
    assert_eq!(
        &bounds,
        expected["bounds"].as_compound().unwrap(),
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

fn links(provider: &Structures, pos: [i32; 2], expected: &Compound, starts: &[Start]) -> Linked {
    let mut order = Vec::new();
    for row in rows(expected, "traversal") {
        let id = row["id"].as_str().unwrap();
        if affecting(id) && !order.contains(&id) {
            order.push(id);
        }
    }
    let auto = provider.linked(pos, starts);
    if order.len() > 1 {
        assert!(matches!(auto, Err(Error::AmbiguousOrder(_))));
        provider.linked_in_order(pos, starts, &order).unwrap()
    } else {
        auto.unwrap()
    }
}

fn compare_links(provider: &Structures, pos: [i32; 2], expected: &Compound, starts: &[Start]) {
    let saved = expected["structures"].as_compound().unwrap();
    let actual = links(provider, pos, expected, starts).references;
    let references = actual
        .iter()
        .map(|(id, v)| (id.clone(), Tag::LongArray(v.clone())))
        .collect::<Compound>();
    assert_eq!(
        &references,
        saved["References"].as_compound().unwrap(),
        "references {pos:?}"
    );
    for (id, values) in &actual {
        let wanted = rows(expected, "traversal")
            .filter(|r| r["id"].as_str() == Some(id))
            .map(|r| pack(position(r)))
            .collect::<Vec<_>>();
        assert_eq!(*values, wanted, "{pos:?} {id}");
    }
}

fn halo(provider: &Structures, targets: &[[i32; 2]], starts: &[Start], owners: &Owners<'_>) {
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
            links(&provider, pos, owners[&pos], &starts).inputs
        });
    }
}

// Extended halos may include more than one family. Check all density
// samples and terrain fields in addition to every start and link.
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
                links(&provider, pos, owners[&pos], &starts).inputs
            });
        }
    }
}

fn family_cases(pack: &DataPack, seed: i64, cases: &[(&str, [i32; 2])]) {
    replay_cases("CRABGEN_FAMILIES_263", pack, seed, cases);
}

fn replay_cases(variable: &str, pack: &DataPack, seed: i64, cases: &[(&str, [i32; 2])]) {
    let dir = input(variable);
    let terrain = overworld(pack, seed).unwrap();
    let provider = Structures::new(pack, &terrain).unwrap();
    for &(case, target) in cases {
        let starts = generate(&provider, &[target]);
        checks::structures_at(&dir, pack, &terrain, case, &[target], |owners, pos| {
            halo(&provider, &[target], &starts, owners);
            links(&provider, pos, owners[&pos], &starts).inputs
        });
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_REMAINING_263 with three mansion cases"]
fn mansion_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    replay_cases(
        "CRABGEN_REMAINING_263",
        &pack,
        12345,
        &[
            ("mansion", [390_679, -1_089_234]),
            ("mansion_alt", [1_314_733, 1_010_426]),
            ("mansion_rejected", [273_080, -377_790]),
        ],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 including all structure sets"]
fn all_normal_overworld_sets_are_registered_once() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let terrain = overworld(&pack, 12345).unwrap();
    let mut expected = BTreeSet::new();
    for path in pack.paths() {
        let Some(key) = path
            .strip_prefix("data/minecraft/worldgen/structure_set/")
            .and_then(|name| name.strip_suffix(".json"))
        else {
            continue;
        };
        let name = format!("minecraft:{key}");
        let descriptor = pack.worldgen("structure_set", &name).unwrap();
        for row in descriptor["structures"].as_array().unwrap() {
            let id = row["structure"].as_str().unwrap();
            let rule = pack.worldgen("structure", id).unwrap();
            let tag = rule["biomes"].as_str().unwrap();
            if starts::biomes(&pack, tag)
                .unwrap()
                .iter()
                .any(|key| terrain.biomes().id(key).is_some())
            {
                expected.insert(name.clone());
                assert_eq!(
                    affecting(id),
                    rule.get("terrain_adaptation").is_some(),
                    "{id}"
                );
            }
        }
    }
    assert_eq!(expected.len(), 18);
    assert_eq!(expected.len(), SUPPORTED_SETS.len());
    assert_eq!(
        expected,
        SUPPORTED_SETS.map(str::to_owned).into_iter().collect()
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_REMAINING_263 with scattered structures"]
fn scattered_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let source = "CRABGEN_REMAINING_263";
    replay_cases(
        source,
        &pack,
        0,
        &[("treasure", [0, -22]), ("beached", [14, 8])],
    );
    replay_cases(
        source,
        &pack,
        12345,
        &[
            ("temple", [-1_184_976, 970_253]),
            ("jungle", [1_545_605, 665_892]),
            ("igloo", [1010, 1004]),
            ("hut", [-824_433, -989_290]),
            ("ship", [1051, 1025]),
        ],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_FAMILIES_263 with the jigsaw cases"]
fn jigsaw_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    family_cases(
        &pack,
        12345,
        &[
            ("snowy", [1007, 1045]),
            ("plains", [229_725, -1_279_267]),
            ("taiga", [-863_687, 677_179]),
            ("savanna", [-252_359, -398_706]),
            ("desert", [-937_017, -360_172]),
            ("city", [382_850, -457_023]),
            ("trail", [-158_061, -136_666]),
            ("outpost", [-1_554_704, 809_517]),
        ],
    );
    family_cases(
        &pack,
        0,
        &[("forest_camp", [11, -11]), ("savanna_camp", [19, 11])],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_FAMILIES_263 with all six portals"]
fn portal_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    family_cases(
        &pack,
        12345,
        &[
            ("portal", [1001, 1043]),
            ("ocean_portal", [1047, 1022]),
            ("mountain_portal", [-588_915, -1_071_018]),
            ("jungle_portal", [581_421, 463_401]),
            ("swamp_portal", [-1_619_698, -288_098]),
            ("desert_portal", [1_590_334, -767_543]),
        ],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_FAMILIES_263 with both monuments"]
fn monument_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    family_cases(
        &pack,
        12345,
        &[("monument", [1037, 1014]), ("monument_south", [1036, 1037])],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_FAMILIES_263 with both strongholds"]
fn stronghold_halos() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    family_cases(&pack, 12345, &[("stronghold", [-105, 124])]);
    family_cases(&pack, 0, &[("stronghold_zero", [-13, -106])]);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_MIXED_263 with mixed"]
fn mixed_adjustments_require_observed_order() {
    let dir = input("CRABGEN_MIXED_263");
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let terrain = overworld(&pack, 12345).unwrap();
    let provider = Structures::new(&pack, &terrain).unwrap();
    for (case, target) in [
        ("mixed", [1004, 1041]),
        ("mixed_pieces", [-158_061, -136_669]),
    ] {
        let starts = generate(&provider, &[target]);
        assert!(matches!(
            provider.linked(target, &starts),
            Err(Error::AmbiguousOrder(at)) if at == target
        ));
        assert!(matches!(
            provider.linked_in_order(target, &starts, &["minecraft:trial_chambers"]),
            Err(Error::InvalidOrder(at)) if at == target
        ));
        if case == "mixed_pieces" {
            let mut ids = ["minecraft:trial_chambers", "minecraft:trail_ruins"];
            let first = provider.linked_in_order(target, &starts, &ids).unwrap();
            ids.reverse();
            let reversed = provider.linked_in_order(target, &starts, &ids).unwrap();
            assert_ne!(first.inputs.pieces(), reversed.inputs.pieces());
            assert_eq!(first.references, reversed.references);
        }
        checks::structures_at(&dir, &pack, &terrain, case, &[target], |owners, pos| {
            halo(&provider, &[target], &starts, owners);
            links(&provider, pos, owners[&pos], &starts).inputs
        });
    }
}
