//! Persistent residents of Java 26.4 swamp huts.

use super::{Entity, Error, Mob, Tag};
use crabgen_java_26_4::scattered_blocks::HutMob;

impl Entity<'static> {
    /// Encode a swamp hut resident with its placement-time region draws.
    ///
    /// # Errors
    ///
    /// Rejects a nonfinite follow-range bonus.
    pub fn hut(at: [i32; 3], uuid: [i32; 4], mob: HutMob) -> Result<Self, Error> {
        let (health, traits) = match mob {
            HutMob::Witch(traits) => (26.0, traits),
            HutMob::Cat { traits, .. } => (10.0, traits),
        };
        let mut fields = Mob {
            health,
            follow_range: 16.0,
            traits,
            persistent: true,
            can_pick_up_loot: false,
        }
        .fields()?;
        match mob {
            HutMob::Witch(_) => fields.extend([
                ("CanJoinRaid".into(), Tag::Byte(1)),
                ("PatrolLeader".into(), Tag::Byte(0)),
                ("Patrolling".into(), Tag::Byte(0)),
                ("Wave".into(), Tag::Int(0)),
            ]),
            HutMob::Cat { royal, .. } => {
                let sound = if royal {
                    "minecraft:royal"
                } else {
                    "minecraft:classic"
                };
                fields.extend([
                    ("AgeLocked".into(), Tag::Byte(0)),
                    ("Age".into(), Tag::Int(0)),
                    ("ForcedAge".into(), Tag::Int(0)),
                    ("InLove".into(), Tag::Int(0)),
                    ("Sitting".into(), Tag::Byte(0)),
                    ("CollarColor".into(), Tag::Byte(14)),
                    ("variant".into(), Tag::String("minecraft:all_black".into())),
                    ("sound_variant".into(), Tag::String(sound.into())),
                ]);
            }
        }
        let [x, y, z] = at.map(f64::from);
        Ok(Self {
            id: mob.id(),
            uuid,
            position: [x + 0.5, y, z + 0.5],
            rotation: [0.0; 2],
            fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::entities::encode;
    use crabgen_nbt::{Limits, decode};
    use crabgen_worldgen::random::{RandomSource, Xoroshiro};
    use std::{env, fs};

    #[test]
    fn hut_traits_consume_eight_region_words() {
        let mut region = Xoroshiro::new(-26_546_713);
        let witch = HutMob::witch(&mut region);
        let cat = HutMob::cat(&mut region).unwrap();
        assert_eq!(region.next_long(), -5_966_925_963_593_697_943);
        let at = [-1, 65, -1];
        let entities = vec![
            Entity::hut(at, [1; 4], witch).unwrap(),
            Entity::hut(at, [2; 4], cat).unwrap(),
        ];
        assert!(encode([-1; 2], entities).unwrap().is_some());
    }

    #[test]
    #[ignore = "requires CRABGEN_SCATTERED from ScatteredBlockVectors"]
    fn stock_hut_residents() {
        let bytes = fs::read(env::var_os("CRABGEN_SCATTERED").unwrap()).unwrap();
        let doc = decode(&bytes, Limits::default()).unwrap();
        let mut count = 0;
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["id"].as_str() != Some("minecraft:swamp_hut") {
                continue;
            }
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let mut region = Xoroshiro::new(target["region_seed"].as_long().unwrap());
                let Tag::IntArray(events) = &target["events"] else {
                    panic!("events")
                };
                let mut entities = Vec::new();
                for &[code, x, y, z] in events.as_chunks::<4>().0 {
                    let mob = match code {
                        -5 => HutMob::witch(&mut region),
                        -6 => HutMob::cat(&mut region).unwrap(),
                        _ => continue,
                    };
                    let expected = target["residents"].as_list().unwrap()[entities.len()]
                        .as_compound()
                        .unwrap();
                    let Tag::IntArray(uuid) = &expected["UUID"] else {
                        panic!("UUID")
                    };
                    entities.push(
                        Entity::hut([x, y, z], uuid.as_slice().try_into().unwrap(), mob).unwrap(),
                    );
                }
                assert_eq!(region.next_long(), target["region_next"].as_long().unwrap());
                let chunk = ["x", "z"].map(|k| target[k].as_int().unwrap());
                count += entities.len();
                let actual = encode(chunk, entities).unwrap().unwrap();
                assert_eq!(actual.root["Entities"], target["residents"]);
            }
        }
        assert_eq!(count, 36);
    }
}
