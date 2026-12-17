mod groups;

use super::*;
use crate::{
    ChunkPlan,
    profile::WorldSettings,
    save::{self, SaveError, Store},
};
use crabgen_java_26_4 as java;
use std::path::Path;

#[path = "../../../test/vanilla/population_inputs.rs"]
mod population_inputs;

#[test]
fn timers_are_reproducible_and_inside_the_constructor_range() {
    for word in [i32::MIN, -6001, -6000, -1, 0, 1, 5999, 6000, i32::MAX] {
        let value = timer([0, 0, 0, word]);
        assert_eq!(timer([0, 0, 0, word]), value);
        assert!((6000..12000).contains(&value.as_int().unwrap()));
    }
}

fn normalize(row: &Tag) -> Compound {
    let mut fields = row.as_compound().unwrap().clone();
    assert!(fields.remove("UUID").is_some());
    for key in ["scute_time", "EggLayTime"] {
        if let Some(value) = fields.get_mut(key) {
            assert!((6000..12000).contains(&value.as_int().unwrap()));
            *value = Tag::Int(0);
        }
    }
    fields
}

fn saved() -> BTreeMap<(i64, [i32; 2]), Vec<Compound>> {
    let mut slots = BTreeMap::new();
    for (run, seed, center) in [
        ("pilot/02-frozen", 12_345, 16_384),
        ("zero-origin/01-frozen", 0, 0),
    ] {
        let path = Path::new("test/runs").join(run).join("world");
        let plan = ChunkPlan::square(512, center, center).unwrap();
        save::visit_records(&path, WorldSettings::normal(seed), &plan, |record| {
            if record.store == Store::Entities {
                let pos = record.entry.pos;
                let mut expected = Vec::new();
                for entity in record.document.root["Entities"].as_list().unwrap() {
                    let kind = entity.as_compound().unwrap()["id"].as_str().unwrap();
                    if [
                        "armadillo",
                        "chicken",
                        "cow",
                        "fox",
                        "pig",
                        "polar_bear",
                        "rabbit",
                        "sheep",
                        "wolf",
                    ]
                    .contains(&kind.trim_start_matches("minecraft:"))
                    {
                        expected.push(normalize(entity));
                    }
                }
                if !expected.is_empty() {
                    assert!(slots.insert((seed, [pos.x, pos.z]), expected).is_none());
                }
            }
            Ok::<(), SaveError>(())
        })
        .unwrap();
    }
    slots
}

#[test]
#[ignore = "requires the stopped 26.4 pilots, CRABGEN_DATA and CRABGEN_PILOTS"]
fn frozen_population_records() {
    let mut slots = saved();
    let mut matched = 0;
    let mut uuids = std::collections::BTreeSet::new();
    population_inputs::visit(|seed, at, plan, _| {
        let mut expected = slots.remove(&(seed, at)).unwrap_or_default();
        let fresh = entities(seed, &plan.inhabitants).unwrap();
        assert_eq!(fresh, entities(seed, &plan.inhabitants).unwrap());
        for entity in &fresh {
            assert!(uuids.insert(entity.uuid));
        }
        if let Some(document) = save::entities::encode(at, fresh).unwrap() {
            let limits = crabgen_nbt::Limits::default();
            let bytes = crabgen_nbt::encode(&document, limits).unwrap();
            let decoded = crabgen_nbt::decode(&bytes, limits).unwrap();
            for row in decoded.root["Entities"].as_list().unwrap() {
                let actual = normalize(row);
                let index = expected.iter().position(|r| *r == actual);
                assert!(
                    index.is_some(),
                    "seed {seed} chunk {at:?} expected {expected:?} got {actual:?}"
                );
                expected.swap_remove(index.unwrap());
                matched += 1;
            }
        }
        assert!(
            expected.is_empty(),
            "seed {seed} chunk {at:?} missing {expected:?}"
        );
    });
    assert!(slots.is_empty());
    assert_eq!(matched, 287);
}
