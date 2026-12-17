use super::super::settlement as records;
use super::*;
use crabgen_data::DataPack;
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn assigned_stand_populates_totals_but_uninitialized_stand_does_not() {
    let id = "minecraft:brewing_stand";
    let mut saved = records::fresh([-1, 100, 0], id).unwrap();
    assert_eq!(saved["total_brew_time"], Tag::Int(0));
    assert_eq!(saved["total_fuel"], Tag::Int(0));
    records::assign(
        id,
        &mut Compound::from([
            ("Fuel".into(), Tag::Byte(0)),
            ("BrewTime".into(), Tag::Short(0)),
            ("Items".into(), Tag::List(TagType::Compound, vec![])),
        ]),
        &mut saved,
    )
    .unwrap();
    assert_eq!(saved["total_brew_time"], Tag::Int(400));
    assert_eq!(saved["total_fuel"], Tag::Int(20));
}

#[test]
fn unexpected_settlement_data_fails_explicitly() {
    for (id, key, value) in [
        ("minecraft:lectern", "Book", Tag::Compound(Compound::new())),
        (
            "minecraft:banner",
            "patterns",
            Tag::List(TagType::Int, vec![Tag::Int(2)]),
        ),
        (
            "minecraft:campfire",
            "Items",
            Tag::List(TagType::End, vec![]),
        ),
        ("minecraft:bell", "components", Tag::Byte(1)),
    ] {
        assert!(
            records::assign(
                id,
                &mut Compound::from([(key.into(), value)]),
                &mut Compound::new()
            )
            .is_err()
        );
    }
    assert!(records::fresh([0; 3], "minecraft:red_bed").is_none());
}

fn check(var: &str, counts: [usize; 3]) {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os(var).unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    let mut totals = [rows.len(), 0, 0];
    for row in rows {
        let targets = row
            .as_compound()
            .unwrap()
            .get("targets")
            .map_or_else(|| std::slice::from_ref(row), |tag| tag.as_list().unwrap());
        for target in targets {
            for (key, total) in ["defaults", "entities"].into_iter().zip(&mut totals[1..]) {
                for item in target.as_compound().unwrap()[key].as_list().unwrap() {
                    let item = item.as_compound().unwrap();
                    let Tag::IntArray(at) = &item["at"] else {
                        panic!("position")
                    };
                    let at = at.as_slice().try_into().unwrap();
                    let state =
                        StateId::new(u16::try_from(item["state"].as_int().unwrap()).unwrap());
                    let input = item.get("input").map(|v| v.as_compound().unwrap().clone());
                    assert_eq!(input.is_some(), key == "entities");
                    let result = block(&registry, at, state, input).unwrap().unwrap();
                    assert_eq!(
                        result,
                        *item["saved"].as_compound().unwrap(),
                        "{at:?} {state:?}"
                    );
                    *total += 1;
                }
            }
        }
    }
    assert_eq!(totals, counts);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_ENTITIES from SettlementEntityVectors"]
fn defaults_and_assignments_across_the_complete_stock_catalog() {
    check("CRABGEN_SETTLEMENT_ENTITIES", [1671, 2436, 2436]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_BLOCKS from SettlementBlockVectors"]
fn defaults_and_assignments_from_natural_starts() {
    check("CRABGEN_SETTLEMENT_BLOCKS", [9, 124, 98]);
}
