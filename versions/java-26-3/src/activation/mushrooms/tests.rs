//! Opt-in replay of the stock Java 26.3 mushroom reference.

use crate::activation::{Change, Pos, Rules, Transition};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use serde_json::Value;
use std::{env, fs, path::PathBuf};

fn state(value: &Value) -> StateId {
    StateId::new(serde_json::from_value(value.clone()).unwrap())
}

fn position(value: &Value) -> Pos {
    ["x", "y", "z"].map(|axis| serde_json::from_value(value[axis].clone()).unwrap())
}

fn check_case(rules: &Rules, air: StateId, site: &Value, case: &Value) {
    let pos @ [x, y, z] = position(site);
    let mushroom = state(&site["mushroom"]);
    // The threshold sweep substitutes its own support at the first site.
    let support = state(&case["support"]);
    let raw = serde_json::from_value(case["brightness"].clone()).unwrap();
    let survives = case["placed"].as_bool().unwrap();
    let after = state(&case["shape"]);
    assert_eq!(after, if survives { mushroom } else { air });
    assert_eq!(
        rules.mushroom_survives(support, raw),
        Some(survives),
        "support {support:?} at {pos:?}, light {raw}"
    );

    // Like the JVM's forced shape control, install a mushroom even when the
    // original placement would fail. Isolate it from unrelated vegetation.
    let read = |at| {
        if at == pos {
            Some(mushroom)
        } else if at == [x, y - 1, z] {
            Some(support)
        } else {
            Some(air)
        }
    };
    let [lx, ly, lz] = pos.map(|v| u16::try_from(v.rem_euclid(16)).unwrap());
    let mut marks = [const { Vec::new() }; 24];
    let section = usize::try_from(y.div_euclid(16) + 4).unwrap();
    marks[section].push(lx + 16 * ly + 256 * lz);
    let actual = rules.transition_with_light(
        [x.div_euclid(16), z.div_euclid(16)],
        &marks,
        read,
        |_, _| unreachable!("no scheduled ticks in the stock mushroom control"),
        |at| (at == pos).then_some(raw),
    );
    let expected = if survives {
        Ok(Transition::default())
    } else {
        Ok(Transition {
            changes: vec![Change {
                position: pos,
                before: mushroom,
                after,
            }],
            ..Transition::default()
        })
    };
    assert_eq!(
        actual, expected,
        "support {support:?} at {pos:?}, light {raw}"
    );
}

fn check_attempts(rules: &Rules, target: &Value, attempts: &[Value]) {
    let pos = position(target);
    assert_eq!(pos, [16_404, 65, 16_393]);
    let support = state(&target["neighbors"][4]);
    assert_eq!(attempts.len(), 3);
    for (attempt, mode) in attempts.iter().zip(["empty", "west", "saved"]) {
        assert_eq!(attempt["mode"], mode);
        let raw = serde_json::from_value(attempt["visible"].clone()).unwrap();
        let placed = attempt["placed"].as_bool().unwrap();
        let events = attempt["events"].as_array().unwrap();
        let calls_at_target = |name: &str| {
            events
                .iter()
                .filter(|e| e["call"] == name && position(e) == pos)
                .count()
        };
        assert_eq!(calls_at_target("raw"), 1);
        assert_eq!(calls_at_target("set"), usize::from(placed));
        assert_eq!(calls_at_target("mark"), usize::from(placed));
        assert_eq!(
            rules.mushroom_survives(support, raw),
            Some(placed),
            "{mode}"
        );
    }
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_MUSHROOM_263 captures"]
fn stock_mushrooms() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&blocks).unwrap();
    let air = blocks.default_state("minecraft:air").unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_MUSHROOM_263").unwrap());
    let fixture: Value =
        serde_json::from_slice(&fs::read(folder.join("mushroom.json")).unwrap()).unwrap();
    assert_eq!(fixture["version"], 1);
    assert_eq!(fixture["data_version"], 5023);
    assert_eq!(fixture["input"]["seed"], 12345);
    let sites = fixture["input"]["sites"].as_array().unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    // Both the short reference and the full --scan include 128 thresholds.
    assert!(sites.len() >= 6);
    assert_eq!(cases.len(), 2 * sites.len() + 128);
    for case in cases {
        let index: usize = serde_json::from_value(case["site"].clone()).unwrap();
        check_case(&rules, air, &sites[index], case);
    }
    check_attempts(&rules, &sites[0], fixture["attempts"].as_array().unwrap());
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_MUSHROOM_EDGE_263"]
fn stock_mushroom_edge() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&blocks).unwrap();
    let air = blocks.default_state("minecraft:air").unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_MUSHROOM_EDGE_263").unwrap());
    let fixture: Value =
        serde_json::from_slice(&fs::read(folder.join("edge.json")).unwrap()).unwrap();
    assert_eq!(fixture["version"], 1);
    assert_eq!(fixture["data_version"], 5023);
    assert_eq!(fixture["seed"], 12345);
    assert_eq!(fixture["update_flags"], 276);
    let site = &fixture["input"];
    assert_eq!(position(site), [16159, 69, 16537]);
    assert_eq!(state(&site["recorded"]), air);
    assert_eq!(
        state(&site["mushroom"]),
        blocks.default_state("minecraft:brown_mushroom").unwrap()
    );
    for (label, raw, survives) in [("forced", 13, false), ("dimmed", 12, true)] {
        let case = &fixture[label];
        assert_eq!(case["brightness"], raw);
        assert_eq!(case["placed"], survives);
        assert_eq!(case["support"], site["neighbors"][4]);
        for i in [0, 1, 2, 3, 5] {
            assert_eq!(state(&site["neighbors"][i]), air);
        }
        check_case(&rules, air, site, case);
    }
}
