//! End city sentries and ship treasure frames.

use super::{Compound, Entity, Tag, TagType};
use crabgen_java_26_4::end_city_blocks::Facing;
use crabgen_worldgen::random::{LegacyRandom, RandomSource};
use sha2::{Digest, Sha256};

impl Entity<'static> {
    /// Supply an End city sentry marker position and UUID. This mob bypasses
    /// spawn finalization. Stock assigns a private random yaw at construction.
    /// Derive a reproducible equivalent from the UUID for fresh worlds, or
    /// supply a recorded angle in the returned entity's rotation.
    #[must_use]
    pub fn shulker(at: [i32; 3], uuid: [i32; 4]) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"CrabGen/shulker/v1\0");
        for word in uuid {
            hash.update(word.to_be_bytes());
        }
        let bytes: [u8; 32] = hash.finalize().into();
        let seed = i64::from_be_bytes(bytes.as_chunks::<8>().0[0]);
        let yaw = LegacyRandom::new(seed).next_float() * 360.0;
        let [x, y, z] = at.map(f64::from);
        let brain = Compound::from([("memories".into(), Tag::Compound(Compound::new()))]);
        Self {
            id: "minecraft:shulker",
            uuid,
            position: [x + 0.5, y, z + 0.5],
            rotation: [yaw, 0.0],
            fields: Compound::from([
                ("AbsorptionAmount".into(), Tag::Float(0.0)),
                ("AttachFace".into(), Tag::Byte(0)),
                ("Brain".into(), Tag::Compound(brain)),
                ("CanPickUpLoot".into(), Tag::Byte(0)),
                ("Color".into(), Tag::Byte(16)),
                ("DeathTime".into(), Tag::Short(0)),
                ("FallFlying".into(), Tag::Byte(0)),
                ("Health".into(), Tag::Float(30.0)),
                ("HurtTime".into(), Tag::Short(0)),
                ("LeftHanded".into(), Tag::Byte(0)),
                ("Peek".into(), Tag::Byte(0)),
                ("PersistenceRequired".into(), Tag::Byte(0)),
                ("attributes".into(), Tag::List(TagType::End, vec![])),
                (
                    "current_impulse_context_reset_grace_time".into(),
                    Tag::Int(0),
                ),
            ]),
        }
    }

    /// Hang the elytra on the inside of the marker's block face opposite
    /// the facing direction. Even at a chunk edge the frame belongs to
    /// the marker chunk.
    #[must_use]
    pub fn elytra(at: [i32; 3], facing: Facing, uuid: [i32; 4]) -> Self {
        let [x, y, z] = at.map(|v| f64::from(v) + 0.5);
        let offset = 15.0 / 32.0;
        let (code, yaw, position) = match facing {
            Facing::South => (3, 0.0, [x, y, z - offset]),
            Facing::West => (4, 90.0, [x + offset, y, z]),
            Facing::North => (2, 180.0, [x, y, z + offset]),
            Facing::East => (5, 270.0, [x - offset, y, z]),
        };
        let item = Compound::from([
            ("id".into(), Tag::String("minecraft:elytra".into())),
            ("count".into(), Tag::Int(1)),
        ]);
        Self {
            id: "minecraft:item_frame",
            uuid,
            position,
            rotation: [yaw, 0.0],
            fields: Compound::from([
                ("Facing".into(), Tag::Byte(code)),
                ("Fixed".into(), Tag::Byte(0)),
                ("Invisible".into(), Tag::Byte(0)),
                ("Item".into(), Tag::Compound(item)),
                ("ItemDropChance".into(), Tag::Float(1.0)),
                ("ItemRotation".into(), Tag::Byte(0)),
                ("block_pos".into(), Tag::IntArray(at.to_vec())),
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        profile::Dimension,
        save::entities::{encode, stable_uuid},
    };
    use crabgen_nbt::{Limits, decode};
    use std::{env, fs};

    #[test]
    fn marker_chunk_owns_the_frame_and_stable_sentry() {
        let at = [-16, 100, -1];
        let first = Entity::shulker(at, [0; 4]);
        assert_eq!(first, Entity::shulker(at, [0; 4]));
        assert!((0.0..360.0).contains(&first.rotation[0]));
        let mut entities = vec![first];
        for (word, facing) in [
            (1, Facing::North),
            (2, Facing::East),
            (3, Facing::South),
            (4, Facing::West),
        ] {
            entities.push(Entity::elytra(at, facing, [word; 4]));
        }
        assert!(encode([-1; 2], entities).unwrap().is_some());
    }

    #[test]
    fn controlled_yaw_at_seed_zero_city() {
        // ShulkerVectors seeds the private source before the stock constructor draws yaw.
        let at = [414, 129, -2028];
        let uuid = stable_uuid(0, Dimension::End, at, "minecraft:shulker", 0);
        let mob = Entity::shulker(at, uuid);
        assert_eq!(mob.rotation.map(f32::to_bits), [0x42ae_95e3, 0]);
    }

    #[test]
    #[ignore = "requires CRABGEN_SHULKERS from ShulkerVectors"]
    fn controlled_shulker_constructors() {
        let bytes = fs::read(env::var_os("CRABGEN_SHULKERS").unwrap()).unwrap();
        let doc = decode(&bytes, Limits::default()).unwrap();
        let rows = doc.root["rows"].as_list().unwrap();
        assert_eq!(rows.len(), 104);
        let mut varying_rotation = false;
        let mut varying_uuid = false;
        for row in rows {
            let row = row.as_compound().unwrap();
            let seed = row["seed"].as_long().unwrap();
            let Tag::IntArray(at) = &row["at"] else {
                panic!("marker")
            };
            let at = at.as_slice().try_into().unwrap();
            let uuid = stable_uuid(seed, Dimension::End, at, "minecraft:shulker", 0);
            let mob = Entity::shulker(at, uuid);
            let chunk = [at[0].div_euclid(16), at[2].div_euclid(16)];
            let actual = encode(chunk, vec![mob]).unwrap().unwrap();
            let saved = &actual.root["Entities"].as_list().unwrap()[0];
            assert_eq!(saved, &row["placed"], "{at:?}");
            assert_eq!(saved, &row["saved"], "{at:?}");

            // Two untouched constructors at each marker need not agree.
            let first = row["first"].as_compound().unwrap();
            let second = row["second"].as_compound().unwrap();
            varying_rotation |= first["Rotation"] != second["Rotation"];
            varying_uuid |= first["UUID"] != second["UUID"];
        }
        assert!(varying_rotation);
        assert!(varying_uuid);
    }

    fn from_marker([code, x, y, z]: [i32; 4], saved: &Compound) -> Entity<'static> {
        let Tag::IntArray(words) = &saved["UUID"] else {
            panic!("UUID")
        };
        let uuid = words.as_slice().try_into().unwrap();
        let at = [x, y, z];
        if code == -5 {
            let mut mob = Entity::shulker(at, uuid);
            let Tag::Float(yaw) = saved["Rotation"].as_list().unwrap()[0] else {
                panic!("yaw")
            };
            assert!((0.0..360.0).contains(&yaw));
            mob.rotation[0] = yaw;
            mob
        } else {
            assert_eq!(code, -6);
            let facing = match saved["Facing"].as_byte().unwrap() {
                2 => Facing::North,
                3 => Facing::South,
                4 => Facing::West,
                5 => Facing::East,
                _ => panic!("facing"),
            };
            Entity::elytra(at, facing, uuid)
        }
    }

    #[test]
    #[ignore = "requires CRABGEN_END_CITY_BLOCKS from EndCityBlockVectors"]
    fn stock_city_residents() {
        let bytes = fs::read(env::var_os("CRABGEN_END_CITY_BLOCKS").unwrap()).unwrap();
        let doc = decode(&bytes, Limits::default()).unwrap();
        let mut counts = [0, 0];
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let Tag::IntArray(events) = &target["events"] else {
                    panic!("events")
                };
                let mut entities = Vec::new();
                let residents = target["residents"].as_list().unwrap();
                for &entry in events.as_chunks::<4>().0 {
                    if !matches!(entry[0], -5 | -6) {
                        continue;
                    }
                    let pair = residents[entities.len()].as_compound().unwrap();
                    assert_eq!(pair["placed"], pair["saved"]);
                    counts[usize::from(entry[0] == -6)] += 1;
                    entities.push(from_marker(entry, pair["saved"].as_compound().unwrap()));
                }
                assert_eq!(entities.len(), residents.len());
                let chunk = ["x", "z"].map(|k| target[k].as_int().unwrap());
                let actual = encode(chunk, entities).unwrap();
                if residents.is_empty() {
                    assert!(actual.is_none());
                    continue;
                }
                let doc = actual.unwrap();
                let values = doc.root["Entities"].as_list().unwrap();
                assert_eq!(values.len(), residents.len());
                for (value, reference) in values.iter().zip(residents) {
                    assert_eq!(value, &reference.as_compound().unwrap()["saved"]);
                }
            }
        }
        assert_eq!(counts, [104, 4]);
    }
}
