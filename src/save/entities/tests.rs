use super::*;

#[test]
fn stable_uuid_has_a_fixed_hash_encoding() {
    // Independent SHA-256 with big-endian fixed integers and u64 byte lengths.
    let uuid = stable_uuid(
        -12_345,
        Dimension::Overworld,
        [-1, 63, -512],
        ELDER_GUARDIAN,
        7,
    );
    assert_eq!(
        uuid,
        [-302_009_872, -717_586_370, -1_605_096_517, 1_311_944_252]
    );
}

mod mansion;
mod placed;
mod reference;
mod settlement;
mod village;

const POSITION: [i32; 2] = [-1, 0];
const BLOCK: [i32; 3] = [-1, 50, 0];

fn cart(loot_seed: i64) -> Entity<'static> {
    Entity::minecart(
        ChestMinecart {
            at: BLOCK,
            loot_seed,
        },
        [5, 4, 3, 2],
    )
}

fn traits() -> SpawnTraits {
    SpawnTraits {
        bonus: -0.03125,
        left_handed: true,
    }
}

#[test]
fn uuid_keys_are_distinct_and_repeatable_in_any_order() {
    let seed = 345;
    let dimension = Dimension::Overworld;
    let original = stable_uuid(seed, dimension, BLOCK, MINECART, 0);
    let variants = [
        stable_uuid(seed + 1, dimension, BLOCK, MINECART, 0),
        stable_uuid(seed, Dimension::Nether, BLOCK, MINECART, 0),
        stable_uuid(seed, dimension, [-1, 51, 0], MINECART, 0),
        stable_uuid(seed, dimension, BLOCK, ELDER_GUARDIAN, 0),
        stable_uuid(seed, dimension, BLOCK, MINECART, 1),
        original,
    ];
    assert_eq!(
        variants.into_iter().collect::<BTreeSet<_>>().len(),
        variants.len()
    );
    for id in variants {
        assert_eq!((id[1] >> 12) & 15, 8);
        assert_eq!(id[2].cast_unsigned() >> 30, 2);
    }
    assert_eq!(stable_uuid(seed, dimension, BLOCK, MINECART, 0), original);
}

#[test]
fn missing_slot_and_mixed_order_survive_bounded_round_trip() {
    assert!(encode(POSITION, vec![]).unwrap().is_none());
    let elder = Entity::elder_guardian(BLOCK, [1, 2, 3, 4], traits()).unwrap();
    let result = encode(POSITION, vec![elder, cart(0)]).unwrap().unwrap();
    let bytes = crabgen_nbt::encode(&result, Limits::default()).unwrap();
    let decoded = crate::save::record::decode(
        &bytes,
        crabgen_anvil::ChunkPos::new(-1, 0),
        crate::save::Store::Entities,
        crate::profile::Dimension::Overworld,
    )
    .unwrap();
    assert_eq!(result, decoded);
    let rows = decoded.root["Entities"].as_list().unwrap();
    let guardian = rows[0].as_compound().unwrap();
    assert_eq!(guardian["id"].as_str(), Some(ELDER_GUARDIAN));
    assert_eq!(guardian["LeftHanded"], Tag::Byte(1));
    assert_eq!(guardian["PersistenceRequired"], Tag::Byte(1));
    assert_eq!(guardian["Health"], Tag::Float(80.0));
    assert_eq!(
        guardian["Pos"].as_list().unwrap(),
        [Tag::Double(-0.5), Tag::Double(50.0), Tag::Double(0.5)]
    );
    let minecart = rows[1].as_compound().unwrap();
    assert_eq!(minecart["id"].as_str(), Some(MINECART));
    assert_eq!(minecart["HasTicked"], Tag::Byte(1));
    assert_eq!(minecart["Pos"].as_list().unwrap()[1], Tag::Double(50.5));
    assert!(!minecart.contains_key("LootTableSeed"));
    assert_eq!(cart(i64::MIN).fields["LootTableSeed"], Tag::Long(i64::MIN));
}

#[test]
fn generic_fresh_mob_keeps_supplied_yaw_and_extra_species_data() {
    let mut fields = Mob {
        health: 8.0,
        follow_range: 16.0,
        traits: traits(),
        persistent: false,
        can_pick_up_loot: false,
    }
    .fields()
    .unwrap();
    fields.insert("Color".into(), Tag::Byte(4));
    let entity = Entity {
        id: "minecraft:sheep",
        uuid: [1; 4],
        position: [-16.0, 65.0, 15.999],
        rotation: [256.0, 0.0],
        fields,
    };
    let result = encode(POSITION, vec![entity]).unwrap().unwrap();
    let record = result.root["Entities"].as_list().unwrap()[0]
        .as_compound()
        .unwrap();
    assert_eq!(record["Color"], Tag::Byte(4));
    assert_eq!(
        record["Rotation"].as_list().unwrap(),
        [Tag::Float(256.0), Tag::Float(0.0)]
    );
}

#[test]
fn rejects_duplicate_misdirected_nonfinite_or_conflicting_inputs() {
    assert!(encode([i32::MAX, 0], vec![]).is_err());
    assert!(encode([0, 0], vec![cart(4)]).is_err());
    assert!(encode(POSITION, vec![cart(4), cart(2)]).is_err());
    for position in [
        [0.0, 40.0, 0.0],
        [-1.0, 50.0, 16.0],
        [-1.0, f64::INFINITY, 0.0],
    ] {
        assert!(
            encode(
                POSITION,
                vec![Entity {
                    position,
                    ..cart(2)
                }]
            )
            .is_err()
        );
    }
    let mut entity = cart(2);
    entity
        .fields
        .insert("UUID".into(), Tag::IntArray(vec![0; 4]));
    assert!(encode(POSITION, vec![entity]).is_err());
    assert!(
        encode(
            POSITION,
            vec![Entity {
                rotation: [f32::NAN, 0.0],
                ..cart(2)
            }]
        )
        .is_err()
    );
    assert!(
        Entity::elder_guardian(
            BLOCK,
            [1; 4],
            SpawnTraits {
                bonus: f64::NAN,
                ..traits()
            }
        )
        .is_err()
    );
}
