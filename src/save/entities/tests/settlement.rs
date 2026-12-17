use super::*;
use std::{env, fs};

pub(super) fn catalog() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_SETTLEMENT_ENTITIES").unwrap()).unwrap();
    crabgen_nbt::decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap()
    .root
}

fn cushion() -> Compound {
    Compound::from([
        ("id".into(), Tag::String(CUSHION.into())),
        (
            "Motion".into(),
            Tag::List(TagType::Double, vec![Tag::Double(0.0); 3]),
        ),
        ("Air".into(), Tag::Short(300)),
        ("Fire".into(), Tag::Short(0)),
        ("Invulnerable".into(), Tag::Byte(0)),
        ("OnGround".into(), Tag::Byte(0)),
        ("PortalCooldown".into(), Tag::Int(0)),
        ("fall_distance".into(), Tag::Double(0.0)),
        ("block_pos".into(), Tag::IntArray(vec![-1, 70, 5])),
        ("color".into(), Tag::String("pink".into())),
        (
            "Pos".into(),
            Tag::List(
                TagType::Double,
                [-0.5, 70.9375, 5.5].map(Tag::Double).into(),
            ),
        ),
        (
            "Rotation".into(),
            Tag::List(TagType::Float, [-450.0, 0.0].map(Tag::Float).into()),
        ),
    ])
}

#[test]
fn cushion_uses_anchor_color_and_reloaded_angles() {
    let entity = Entity::cushion(cushion(), [0; 4]).unwrap();
    assert_eq!(
        entity.rotation.map(f32::to_bits),
        [-90.0, 0.0].map(f32::to_bits)
    );
    let doc = encode([-1, 0], vec![entity]).unwrap().unwrap();
    let record = doc.root["Entities"].as_list().unwrap()[0]
        .as_compound()
        .unwrap();
    assert_eq!(record["color"].as_str(), Some("pink"));
    assert_eq!(record["block_pos"], Tag::IntArray(vec![-1, 70, 5]));
}

#[test]
fn cushion_rejects_unexpected_payloads() {
    for (field, tag) in [
        ("color", Tag::String("unknown".into())),
        ("block_pos", Tag::IntArray(vec![0, 70, 5])),
        ("id", Tag::String("minecraft:cat".into())),
        ("Fire", Tag::Short(1)),
        ("Passengers", Tag::List(TagType::End, vec![])),
    ] {
        let mut input = cushion();
        input.insert(field.into(), tag);
        assert!(Entity::cushion(input, [0; 4]).is_err());
    }
}

#[test]
#[ignore = "requires CRABGEN_SETTLEMENT_ENTITIES from SettlementEntityVectors"]
fn all_abandoned_camp_cushions_match_stock_after_load() {
    let doc = catalog();
    let mut compared = 0;
    for row in doc["rows"].as_list().unwrap() {
        for item in row.as_compound().unwrap()["mobs"].as_list().unwrap() {
            let record = item.as_compound().unwrap();
            let mut input = record["placed"].as_compound().unwrap().clone();
            if input["id"].as_str() != Some(CUSHION) {
                continue;
            }
            let Some(Tag::IntArray(uuid)) = input.remove("UUID") else {
                panic!("uuid")
            };
            let Tag::IntArray(at) = &input["block_pos"] else {
                panic!("block_pos")
            };
            let chunk = [at[0] >> 4, at[2] >> 4];
            let entity = Entity::cushion(input, uuid.try_into().unwrap()).unwrap();
            let rebuilt = encode(chunk, vec![entity]).unwrap().unwrap();
            assert_eq!(
                rebuilt.root["Entities"].as_list().unwrap()[0],
                record["saved"]
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 896);
}
