//! Synthetic validation and opt-in checks against the local vanilla state report.

#![cfg(test)]

use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, Error, StateId},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn fixture() -> Value {
    // The row order, numeric IDs and lexicographic property order deliberately differ.
    json!({
        "minecraft:empty": { "states": [{ "id": 3, "default": true }] },
        "minecraft:example": {
            "properties": { "wet": ["yes","no"], "face": ["x","y"] },
            "states": [
                { "id": 2, "properties": {"face":"x", "wet":"yes"} },
                { "id": 1, "properties": {"face":"y", "wet":"yes"} },
                { "id": 0, "default":true, "properties": {"face":"x", "wet":"no"} },
                { "id": 4, "properties": {"face":"y", "wet":"no"} }
            ]
        }
    })
}

#[test]
fn defaults_and_complete_states_round_trip() {
    let registry = BlockRegistry::from_report(&fixture()).unwrap();
    assert_eq!(registry.block_count(), 2);
    assert_eq!(registry.state_count(), 5);
    assert_eq!(registry.default_state("empty"), Some(StateId::new(3)));
    assert_eq!(registry.default_state("other:empty"), None);
    assert!(registry.state(StateId::new(5)).is_none());
    assert!(registry.state(StateId::new(u16::MAX)).is_none());

    let default = registry.default_state("minecraft:example").unwrap();
    let state = registry.state(default).unwrap();
    assert_eq!(state.id().get(), 0);
    assert_eq!(state.name(), "minecraft:example");
    assert!(state.is_default());
    assert_eq!(state.properties().count(), 2);
    assert_eq!(state.palette_properties().count(), 0);

    let props = BTreeMap::from([
        (String::from("wet"), String::from("yes")),
        (String::from("face"), String::from("y")),
    ]);
    let key = registry.state_id("example", &props).unwrap();
    assert_eq!(key.get(), 1);
    assert_eq!(
        registry
            .state_id("example", [("wet", "yes"), ("face", "y")])
            .unwrap(),
        key
    );
    assert!(!registry.state(key).unwrap().is_default());
    assert_eq!(registry.state(key).unwrap().palette_properties().count(), 2);

    for id in 0..5 {
        let state = registry.state(StateId::new(id)).unwrap();
        assert_eq!(
            registry.state_id(state.name(), state.properties()).unwrap(),
            state.id()
        );
        assert_eq!(
            registry
                .state_id(state.name(), state.palette_properties())
                .unwrap(),
            state.id()
        );
    }
}

#[test]
fn invalid_lookups_never_fall_back_to_a_default() {
    let registry = BlockRegistry::from_report(&fixture()).unwrap();
    assert!(matches!(
        registry.state_id("other", [("face", "x")]),
        Err(Error::UnknownBlock(_))
    ));
    for bad in [
        &[("wet", "yes")][..],
        &[("face", "y"), ("wet", "bad")],
        &[("face", "x"), ("unknown", "yes")],
        &[("face", "x"), ("face", "y"), ("wet", "yes")],
    ] {
        assert!(matches!(
            registry.state_id("example", bad.iter().copied()),
            Err(Error::InvalidProperties(_))
        ));
    }
    assert!(registry.state_id("empty", [("extra", "x")]).is_err());
}

#[test]
fn malformed_reports_are_rejected() {
    assert!(BlockRegistry::from_report(&json!({})).is_err());
    for (pointer, replacement) in [
        ("/minecraft:example/states/0/id", json!(3)),
        ("/minecraft:example/states/0/id", json!(5)),
        ("/minecraft:example/states/0/id", json!(-1)),
        ("/minecraft:example/states/0/id", json!(65536)),
        ("/minecraft:example/states/2/default", json!(false)),
        ("/minecraft:example/states/2/default", json!("true")),
        ("/minecraft:example/states/0/properties/wet", json!("no")),
        (
            "/minecraft:example/states/0/properties/wet",
            json!("unknown"),
        ),
        (
            "/minecraft:example/states/0/properties",
            json!({"wet":"yes"}),
        ),
        ("/minecraft:example/properties/wet", json!(["yes", "yes"])),
        ("/minecraft:example/properties/wet", json!([])),
        ("/minecraft:example/properties", Value::Null),
        ("/minecraft:empty/states", json!([])),
    ] {
        let mut report = fixture();
        *report.pointer_mut(pointer).unwrap() = replacement;
        assert!(BlockRegistry::from_report(&report).is_err(), "{pointer}");
    }

    let mut report = fixture();
    report["minecraft:example"]["states"][0]["default"] = json!(true);
    assert!(BlockRegistry::from_report(&report).is_err());
    let mut report = fixture();
    report["minecraft:example"]["states"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(BlockRegistry::from_report(&report).is_err());
}

#[test]
#[ignore = "requires test/runs/data-dev/26.4 with reports"]
fn every_stock_state_resolves_both_ways() {
    let pack = DataPack::open("../../test/runs/data-dev/26.4").unwrap();
    stock_registry(&pack, 1311, 37_840, 35_891);
}

#[test]
#[ignore = "requires test/runs/data-dev/26.3 with reports"]
fn every_26_3_state_resolves_both_ways() {
    let pack = DataPack::open_for("../../test/runs/data-dev/26.3", "26.3").unwrap();
    stock_registry(&pack, 1286, 35_723, 33_774);
}

#[test]
#[ignore = "requires both releases with reports"]
fn block_registry_binding_rejects_cross_release_and_unverified_reports() {
    let older = DataPack::open_for("../../test/runs/data-dev/26.3", "26.3").unwrap();
    let newer = DataPack::open("../../test/runs/data-dev/26.4").unwrap();
    let states = BlockRegistry::load(&older).unwrap();
    assert!(!states.is_for(&newer));
    assert!(states.is_for(&older));
    let report = older.json("reports/blocks.json").unwrap();
    assert!(!BlockRegistry::from_report(&report).unwrap().is_for(&older));
}

fn stock_registry(pack: &DataPack, blocks: usize, states: usize, deepslate: u16) {
    let registry = BlockRegistry::load(pack).unwrap();
    assert!(registry.is_for(pack));
    let report = pack.json("reports/blocks.json").unwrap();
    assert_eq!(registry.block_count(), blocks);
    assert_eq!(registry.state_count(), states);
    assert_eq!(
        registry.default_state("deepslate"),
        Some(StateId::new(deepslate))
    );
    let mut visited = 0;
    for (name, block) in report.as_object().unwrap() {
        for row in block["states"].as_array().unwrap() {
            let key = StateId::new(u16::try_from(row["id"].as_u64().unwrap()).unwrap());
            let state = registry.state(key).unwrap();
            assert_eq!(state.name(), name);
            let props: BTreeMap<_, _> = row
                .get("properties")
                .into_iter()
                .flat_map(|p| p.as_object().unwrap())
                .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
                .collect();
            assert_eq!(state.properties().collect::<BTreeMap<_, _>>(), props);
            assert_eq!(state.is_default(), row["default"] == true);
            if state.is_default() {
                assert_eq!(registry.default_state(name), Some(key));
            }
            assert_eq!(registry.state_id(name, props).unwrap(), key);
            assert_eq!(
                registry.state_id(name, state.palette_properties()).unwrap(),
                key
            );
            visited += 1;
        }
    }
    assert_eq!(visited, registry.state_count());
}
