use super::*;
use crate::templates::Template;
use crabgen_data::DataPack;
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn hopper_drops_spurious_loot_seed_and_retains_transfer_cooldown() {
    let mut input = Compound::from([
        ("Items".into(), Tag::List(TagType::End, vec![])),
        ("LootTableSeed".into(), Tag::Long(48)),
        ("TransferCooldown".into(), Tag::Int(0)),
    ]);
    let mut saved = Compound::new();
    container("minecraft:hopper", &mut input, &mut saved).unwrap();
    assert_eq!(saved["TransferCooldown"], Tag::Int(0));
    assert_eq!(saved["Items"].as_list().unwrap(), []);
    assert!(!saved.contains_key("LootTableSeed"));
}

#[test]
fn reject_missing_pot_sides_and_mixed_spawner_configs() {
    let mut input = Compound::from([("sherds".into(), Tag::Compound(Compound::new()))]);
    assert!(container("minecraft:decorated_pot", &mut input, &mut Compound::new()).is_err());
    let mut input = Compound::from([
        (
            "normal_config".into(),
            Tag::String("minecraft:trial_chamber/breeze/normal".into()),
        ),
        (
            "ominous_config".into(),
            Tag::String("minecraft:trial_chamber/melee/husk/ominous".into()),
        ),
    ]);
    assert!(super::super::trial::spawner(&mut input, &mut Compound::new()).is_err());
    assert!(super::super::trial::vault(&mut Compound::new(), &mut Compound::new()).is_err());
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TRIAL_BLOCKS from TrialBlockVectors"]
fn all_fresh_trial_payloads_match_stock() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_TRIAL_BLOCKS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 6);
    let mut loads = 0;
    for row in rows {
        for target in row.as_compound().unwrap()["targets"].as_list().unwrap() {
            for tag in target.as_compound().unwrap()["entities"].as_list().unwrap() {
                let entity = tag.as_compound().unwrap();
                let Tag::IntArray(at) = &entity["at"] else {
                    panic!("position")
                };
                let position = at.as_slice().try_into().unwrap();
                let state = StateId::new(u16::try_from(entity["state"].as_int().unwrap()).unwrap());
                let input = entity["input"].as_compound().unwrap().clone();
                let saved = block(&registry, position, state, Some(input))
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    saved,
                    *entity["saved"].as_compound().unwrap(),
                    "{position:?}"
                );
                loads += 1;
            }
        }
    }
    assert_eq!(loads, 904);
}

#[test]
#[ignore = "requires CRABGEN_DATA with 26.4 registry reports"]
fn every_raw_trial_template_is_accepted() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let mut totals = [0; 2];
    for path in data.paths().filter(|name| {
        name.starts_with("data/minecraft/structure/trial_chambers/")
            && name.strip_suffix(".nbt").is_some()
    }) {
        let template = Template::decode(&data.bytes(path).unwrap(), &registry).unwrap();
        totals[0] += 1;
        for cell in template.blocks() {
            let Some(input) = cell.nbt.clone() else {
                continue;
            };
            let state = template.palettes()[0][cell.palette_index];
            if matches!(
                registry.state(state).unwrap().name(),
                "minecraft:jigsaw" | "minecraft:structure_block"
            ) {
                continue;
            }
            let saved = block(&registry, cell.position, state, Some(input))
                .unwrap()
                .unwrap();
            assert!(saved["components"].as_compound().unwrap().is_empty());
            totals[1] += 1;
        }
    }
    assert_eq!(totals, [191, 45]);
}
