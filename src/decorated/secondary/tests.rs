//! Match the direct stock requests from `ChunkStatusVectors.java`.
use super::*;
use crate::palette::{Kind, Palette};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_java_26_4::spawn_traits::Difficulty;
use crabgen_scheduler::Pool;
use std::{collections::BTreeMap, env, path::PathBuf};

fn run(dimension: Dimension, [x, z]: Pos, threads: usize) -> Report {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let plan = ChunkPlan::square(16, x * 16 + 8, z * 16 + 8).unwrap();
    let mut pool = Pool::new(threads, 1, 24 << 20).unwrap();
    generate(
        &data,
        (WorldSettings::normal(12345), Difficulty::Normal),
        dimension,
        &plan,
        &mut Compute::Dedicated(&mut pool),
        &Cancellation::default(),
        |_| (),
    )
    .unwrap()
}

fn sections(value: &Tag) -> BTreeMap<i8, &Compound> {
    let sections = value.as_list().unwrap();
    let by_y: BTreeMap<_, _> = sections
        .iter()
        .map(|tag| {
            let fields = tag.as_compound().unwrap();
            (fields["Y"].as_byte().unwrap(), fields)
        })
        .collect();
    assert_eq!(sections.len(), by_y.len());
    by_y
}

fn compare_sections(at: Pos, generated: &Tag, reference: &Tag) {
    let left = sections(generated);
    let right = sections(reference);
    let blocks = |values: &BTreeMap<i8, &Compound>| {
        values
            .iter()
            .filter_map(|(y, s)| s.contains_key("block_states").then_some(*y))
            .collect::<Vec<_>>()
    };
    let levels = blocks(&left);
    assert_eq!(levels, blocks(&right), "{at:?}");
    for y in -1..=16 {
        for key in ["SkyLight", "BlockLight"] {
            let a = left.get(&y).and_then(|s| s.get(key));
            let b = right.get(&y).and_then(|s| s.get(key));
            if a != b {
                eprintln!(
                    "{at:?} light {key} Y={y} actual={} stock={}",
                    a.is_some(),
                    b.is_some()
                );
            }
        }
    }
    for y in levels {
        let (a, b) = (left[&y], right[&y]);
        assert_eq!(a.get("noise_biomes"), b.get("noise_biomes"));
        for (key, kind) in [
            ("block_states", Kind::BlockStates),
            ("biomes", Kind::Biomes),
        ] {
            let actual = Palette::decode(&a[key], kind).unwrap();
            let expected = Palette::decode(&b[key], kind).unwrap();
            let changes = actual
                .states()
                .zip(expected.states())
                .filter(|(x, y)| x != y)
                .count();
            assert_eq!(changes, 0, "{at:?} {key} {:?}", a["Y"]);
        }
    }
}

fn compare_residents(at: Pos, actual: &Tag, expected: &Tag) {
    let actual = actual.as_list().unwrap();
    let expected = expected.as_list().unwrap();
    assert_eq!(actual.len(), expected.len(), "{at:?} residents");
    for (left, right) in actual.iter().zip(expected) {
        let a = left.as_compound().unwrap();
        let b = right.as_compound().unwrap();
        assert_eq!(a.len(), b.len());
        assert_eq!(a["Pos"], b["Pos"]);
        let mut differences = Vec::new();
        for (key, value) in b {
            if a.get(key) == Some(value) {
                continue;
            }
            if key == "UUID" {
                continue;
            }
            if key == "Rotation" && b["id"].as_str() == Some("minecraft:shulker") {
                let yaw = a["Rotation"].as_list().unwrap();
                assert_eq!(yaw[1], value.as_list().unwrap()[1]);
                continue;
            }
            differences.push(key);
        }
        assert_eq!(
            differences.len(),
            0,
            "{at:?} {:?} differing {differences:?}",
            a["id"]
        );
    }
}

fn compare(dimension: Dimension, center: Pos) {
    let output = run(dimension, center, 2);
    assert_eq!(output.prepared, 49);
    assert_eq!(output.records.len(), 1);
    assert_eq!(output.support.len(), 528);
    let path = PathBuf::from(env::var_os("CRABGEN_DIRECT_FULL").unwrap())
        .join(dimension.directory())
        .join("region");
    let mut files = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut changes = BTreeMap::new();
    for record in output.records.iter().chain(&output.support) {
        let at @ [x, z] = record.position;
        assert!(seen.insert(at));
        let distance = x.abs_diff(center[0]).max(z.abs_diff(center[1]));
        assert!(distance <= 11);
        let position = ChunkPos::new(x, z);
        let region = position.region();
        let file = files
            .entry((region.x(), region.z()))
            .or_insert_with(|| Region::open(path.join(region.file_name())).unwrap());
        let bytes = file
            .read(position, crabgen_anvil::Limits::default())
            .unwrap()
            .unwrap();
        let expected = crabgen_nbt::decode(&bytes, crabgen_nbt::Limits::default())
            .unwrap()
            .root;
        let actual = crabgen_nbt::decode(&record.terrain, crabgen_nbt::Limits::default())
            .unwrap()
            .root;
        assert_eq!(actual["status"], expected["status"], "{at:?}");
        if distance >= 3 {
            assert_eq!(actual, expected, "{at:?}");
            assert!(record.entities.is_none() && record.points.is_none());
        } else {
            compare_sections(at, &actual["sections"], &expected["sections"]);
            for key in expected.keys().filter(|k| k.as_str() != "sections") {
                if expected.get(key) != actual.get(key) {
                    if key == "entities" {
                        compare_residents(at, &actual[key], &expected[key]);
                        continue;
                    }
                    *changes.entry((distance, key.clone())).or_insert(0) += 1;
                }
            }
        }
    }
    assert_eq!(changes, BTreeMap::new());
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIRECT_FULL from ChunkStatusVectors"]
fn direct_nether() {
    compare(Dimension::Nether, [-97, 5]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIRECT_FULL from ChunkStatusVectors"]
fn direct_end() {
    compare(Dimension::End, [-120, -78]);
}
