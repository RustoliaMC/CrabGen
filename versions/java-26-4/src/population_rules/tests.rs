use super::*;
use crate as java;
use serde_json::Value;

#[path = "../../../../test/vanilla/population_inputs.rs"]
mod population_inputs;

#[test]
fn light_unpacks_coordinates_and_implicit_sky() {
    let mut layers = std::array::from_fn(|_| light::Section::default());
    let mut layer = Box::new([0; 2048]);
    layer[2047] = 0x98;
    layers[4].sky = Some(layer);
    assert_eq!(brightness(&layers, [-2, -1, -1]), 8);
    assert_eq!(brightness(&layers, [-1, -1, -1]), 9);
    assert_eq!(brightness(&layers, [0, -17, 0]), 0);
    assert_eq!(brightness(&layers, [0, 0, 0]), 15);
    let mut layer = Box::new([0; 2048]);
    layer[2047] = 0xad;
    layers[4].block = Some(layer);
    assert_eq!(brightness(&layers, [-2, -1, -1]), 13);
    assert_eq!(brightness(&layers, [-1, -1, -1]), 10);
}

fn describe(resident: &Resident) -> Value {
    let mut row = serde_json::json!({
        "id": resident.request.candidate.group.creature.id(),
        "position": resident.request.candidate.position,
        "yaw": f64::from(resident.request.yaw),
        "age": resident.age,
        "bonus_bits": resident.traits.bonus.to_bits(),
        "left": resident.traits.left_handed,
        "variant": "",
        "sound": "",
        "color": -1,
        "held": "",
    });
    match resident.appearance {
        Appearance::Plain => (),
        Appearance::Farm { variant, sound } | Appearance::Wolf { variant, sound } => {
            row["variant"] = variant.into();
            row["sound"] = sound.into();
        }
        Appearance::Fox { kind, held } => {
            row["variant"] = kind.into();
            row["held"] = held.unwrap_or_default().into();
        }
        Appearance::Rabbit { kind } => row["color"] = kind.into(),
        Appearance::Sheep { color } => row["color"] = color.into(),
        other => panic!("unexpected species in frozen pilots {other:?}"),
    }
    row
}

#[test]
#[ignore = "requires verified CRABGEN_DATA and CRABGEN_PILOTS from population_inputs.py"]
fn frozen_pilots() {
    let mut matched = 0;
    population_inputs::visit(|seed, at, plan, payload| {
        let mut expected: Vec<Value> = serde_json::from_slice(payload).unwrap();
        // Distinct members may share a position. Compare full records as
        // a multiset because the save need not retain insertion order.
        for resident in &plan.inhabitants {
            let actual = describe(resident);
            let index = expected.iter().position(|r| *r == actual);
            assert!(
                index.is_some(),
                "seed {seed} chunk {at:?} expected {expected:?} got {actual}"
            );
            expected.swap_remove(index.unwrap());
            matched += 1;
        }
        assert!(
            expected.is_empty(),
            "seed {seed} chunk {at:?} missing {expected:?}"
        );
    });
    assert_eq!(matched, 287);
}

#[test]
#[ignore = "requires 26.4 data and PopulationRuleVectors"]
fn all_predicates_and_sounds() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = crabgen_data::blocks::BlockRegistry::load(&data).unwrap();
    let cells = blocks::load(&data, &blocks).unwrap();
    let text =
        std::fs::read_to_string(std::env::var_os("CRABGEN_POPULATION_RULES").unwrap()).unwrap();
    let mut lines = text.lines();
    for sound in species::SOUNDS {
        assert_eq!(
            lines
                .next()
                .unwrap()
                .split_ascii_whitespace()
                .skip(1)
                .collect::<Vec<_>>(),
            sound
        );
    }
    let mut mismatches = std::collections::BTreeSet::new();
    assert_eq!(cells.len(), 37_840);
    for (i, cell) in cells.iter().enumerate() {
        let line = lines.next().unwrap();
        let expected = format!("{i} {} {} {}", cell.flags, cell.ground, cell.empty);
        if line != expected {
            let state = blocks
                .state(StateId::new(u16::try_from(i).unwrap()))
                .unwrap();
            mismatches.insert((
                state.name().to_owned(),
                line.split_once(' ').unwrap().1.to_owned(),
                expected.split_once(' ').unwrap().1.to_owned(),
            ));
        }
    }
    assert!(lines.next().is_none());
    assert!(mismatches.is_empty(), "{mismatches:?}");
}
