use super::*;
use crabgen_java_26_4::mansion_blocks::Resident;
use std::{env, fs};

#[test]
#[ignore = "requires CRABGEN_MANSION_BLOCKS from MansionBlockVectors"]
fn mansion_resident_payloads_after_reload() {
    let bytes = fs::read(env::var_os("CRABGEN_MANSION_BLOCKS").unwrap()).unwrap();
    let doc = crabgen_nbt::decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let mut count = 0;
    for row in doc.root["rows"].as_list().unwrap() {
        for target in row.as_compound().unwrap()["targets"].as_list().unwrap() {
            let target = target.as_compound().unwrap();
            let mobs = target["mobs"].as_list().unwrap();
            let Tag::IntArray(trace) = &target["events"] else {
                panic!("events")
            };
            let (events, tail) = trace.as_chunks::<5>();
            assert_eq!(tail, &[] as &[i32]);
            for &[x, y, z, code, index] in events {
                if code != -3 {
                    continue;
                }
                let saved = mobs[usize::try_from(index).unwrap()].as_compound().unwrap();
                let Tag::IntArray(uuid) = &saved["UUID"] else {
                    panic!("uuid")
                };
                // Placement separately verifies the exact region rolls.
                let attr = saved["attributes"].as_list().unwrap()[0]
                    .as_compound()
                    .unwrap();
                let modifier = attr["modifiers"].as_list().unwrap()[0]
                    .as_compound()
                    .unwrap();
                let Tag::Double(bonus) = modifier["amount"] else {
                    panic!("bonus")
                };
                let traits = SpawnTraits {
                    bonus,
                    left_handed: saved["LeftHanded"] == Tag::Byte(1),
                };
                let profile = match saved["id"].as_str().unwrap() {
                    "minecraft:evoker" => Resident::Evoker(traits),
                    "minecraft:allay" => Resident::Allay(traits),
                    "minecraft:vindicator" => Resident::Vindicator(
                        traits,
                        crabgen_java_26_4::spawn_traits::Enchantments::default(),
                    ),
                    other => panic!("resident {other}"),
                };
                let entity =
                    Entity::mansion([x, y, z], profile, uuid.as_slice().try_into().unwrap())
                        .unwrap();
                super::placed::compare([x >> 4, z >> 4], entity, saved);
                count += 1;
            }
        }
    }
    assert_eq!(count, 59);
}
