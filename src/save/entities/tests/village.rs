use super::*;
use crate::save::entities::village::village;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_java_26_4::{
    template_entities::{self, VillageRules},
    templates::{Template, Transform},
};
use crabgen_worldgen::random::{RandomSource, Xoroshiro};
use std::env;

fn private(saved: &Compound) -> DrownedAttributes {
    let attr = |id| {
        saved["attributes"]
            .as_list()
            .unwrap()
            .iter()
            .find_map(|tag| {
                let entry = tag.as_compound().unwrap();
                (entry["id"].as_str() == Some(id)).then_some(entry)
            })
            .unwrap()
    };
    let Tag::Double(reinforcements) = attr("minecraft:spawn_reinforcements")["base"] else {
        panic!("base")
    };
    let Tag::Double(knockback) = attr("minecraft:knockback_resistance")["modifiers"]
        .as_list()
        .unwrap()[0]
        .as_compound()
        .unwrap()["amount"]
    else {
        panic!("bonus")
    };
    DrownedAttributes {
        reinforcements,
        knockback,
        leader: None,
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_ENTITIES from SettlementEntityVectors"]
fn reload_village_pool_entities_with_live_region_draws() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let rules = VillageRules::load(&data).unwrap();
    let doc = super::settlement::catalog();
    let mut totals = [0, 0, 0];
    for (index, key) in ["rows", "controls"].into_iter().enumerate() {
        for row in doc[key].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            let name = row["name"].as_str().unwrap();
            let mobs = row["mobs"].as_list().unwrap();
            if mobs.is_empty() || !name.starts_with("minecraft:village/") {
                continue;
            }
            let template = Template::load(&data, &blocks, name).unwrap();
            assert_eq!(template.entities().len(), mobs.len());
            let mut region = Xoroshiro::new(row["seed"].as_long().unwrap());
            let mut mounted = false;
            for (raw, mob) in template.entities().iter().zip(mobs) {
                let transform = Transform {
                    origin: [-24, 36, 67],
                    ..Transform::default()
                };
                let pos = transform.point(raw.position).unwrap();
                let mut source = raw.nbt.clone();
                source.remove("UUID");
                source.insert(
                    "Pos".into(),
                    Tag::List(TagType::Double, pos.map(Tag::Double).into()),
                );
                source
                    .entry("Rotation".into())
                    .or_insert_with(|| Tag::List(TagType::Float, vec![Tag::Float(0.0); 2]));
                let finalize = source["id"].as_str() != Some("minecraft:armor_stand");
                let result =
                    rules.resident(source, finalize, "minecraft:snowy_plains", &mut region);
                let record = mob.as_compound().unwrap();
                if let Some(vehicle) = record.get("vehicle") {
                    assert!(
                        matches!(result,Err(template_entities::Error::Vehicle(id)) if Some(id)==vehicle.as_str())
                    );
                    totals[2] += 1;
                    mounted = true;
                    continue;
                }
                let resident = result.unwrap();
                let saved = record["saved"].as_compound().unwrap();
                let Tag::IntArray(words) = &saved["UUID"] else {
                    panic!("uuid")
                };
                let uuid = words.as_slice().try_into().unwrap();
                let fresh = Entity::village(&resident, uuid).unwrap();
                let entity = if resident.id() == "minecraft:zombie_villager" {
                    assert_eq!(fresh, Entity::village(&resident, uuid).unwrap());
                    village(&resident, uuid, Some(private(saved))).unwrap()
                } else {
                    fresh
                };
                let [x, _, z] = resident.at();
                super::placed::compare([x >> 4, z >> 4], entity, saved);
                totals[index] += 1;
            }
            if !mounted {
                assert_eq!(region.next_long(), row["next"].as_long().unwrap(), "{name}");
            }
        }
    }
    assert_eq!(totals, [54, 70, 1]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_ENTITIES from SettlementEntityVectors"]
fn reload_outpost_cages_with_live_region_draws() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let rules = VillageRules::load(&data).unwrap();
    let doc = super::settlement::catalog();
    let mut total = 0;
    for row in doc["outposts"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let name = row["name"].as_str().unwrap();
        let template = Template::load(&data, &blocks, name).unwrap();
        let mobs = row["mobs"].as_list().unwrap();
        assert_eq!(template.entities().len(), mobs.len());
        let mut region = Xoroshiro::new(row["seed"].as_long().unwrap());
        for (raw, mob) in template.entities().iter().zip(mobs) {
            let mut source = raw.nbt.clone();
            source.remove("UUID");
            // RelicBlockVectors checks these transforms independently.
            let record = mob.as_compound().unwrap();
            let placed = record["placed"].as_compound().unwrap();
            for key in ["Pos", "Rotation"] {
                source.insert(key.into(), placed[key].clone());
            }
            let resident = rules
                .resident(source, true, "minecraft:snowy_plains", &mut region)
                .unwrap();
            let saved = record["saved"].as_compound().unwrap();
            let Tag::IntArray(words) = &saved["UUID"] else {
                panic!("uuid")
            };
            let entity = Entity::village(&resident, words.as_slice().try_into().unwrap()).unwrap();
            let [x, _, z] = resident.at();
            super::placed::compare([x >> 4, z >> 4], entity, saved);
            total += 1;
        }
        assert_eq!(region.next_long(), row["next"].as_long().unwrap(), "{name}");
    }
    assert_eq!(total, 9);
}

#[test]
fn placement_preserves_angles_over_180_and_requires_both_fields() {
    let mut nbt = Compound::from([
        (
            "Pos".into(),
            Tag::List(TagType::Double, [-1.25, 72.0, 18.5].map(Tag::Double).into()),
        ),
        (
            "Rotation".into(),
            Tag::List(TagType::Float, [270.0, 0.0].map(Tag::Float).into()),
        ),
    ]);
    let (position, rotation) = super::super::settlement::placement(&mut nbt).unwrap();
    assert_eq!(
        position.map(f64::to_bits),
        [-1.25, 72.0, 18.5].map(f64::to_bits)
    );
    assert_eq!(rotation.map(f32::to_bits), [270.0, 0.0].map(f32::to_bits));
    assert!(super::super::settlement::placement(&mut nbt).is_err());
}
