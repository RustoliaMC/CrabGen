//! Nether bastion residents after template placement and spawn finalization.
use super::{Compound, Entity, Error, Mob, Tag, TagType};
use crabgen_java_26_4::bastion::{Profile, Resident};

impl Entity<'static> {
    /// Prepare a persistent bastion resident with the transformed position,
    /// equipment and region draws supplied by the placement callback.
    ///
    /// # Errors
    ///
    /// Rejects invalid follow-range bonuses or unsupported hunting timers.
    pub fn bastion(resident: Resident, uuid: [i32; 4]) -> Result<Self, Error> {
        let (health, follow_range) = match resident.profile {
            Profile::Hoglin { .. } => (40.0, 16.0),
            Profile::Brute => (50.0, 12.0),
            Profile::Piglin { .. } => (16.0, 16.0),
        };
        let mut fields = Mob {
            health,
            follow_range,
            traits: resident.traits,
            persistent: true,
            can_pick_up_loot: !matches!(resident.profile, Profile::Hoglin { .. }),
        }
        .fields()?;
        // All five stock resident templates carry the same grounded pose.
        let motion = [0.0, -0.078_400_001_525_878_9, 0.0];
        fields.extend([
            (
                "Motion".into(),
                Tag::List(TagType::Double, motion.map(Tag::Double).into()),
            ),
            ("Fire".into(), Tag::Short(-1)),
            ("OnGround".into(), Tag::Byte(1)),
            ("TimeInOverworld".into(), Tag::Int(0)),
            ("IsImmuneToZombification".into(), Tag::Byte(0)),
        ]);
        match resident.profile {
            Profile::Hoglin { baby } => hoglin(&mut fields, baby)?,
            Profile::Brute => brute(&mut fields, resident.at),
            Profile::Piglin {
                crossbow,
                cooldown,
                armor,
                enchantments,
            } => piglin(&mut fields, crossbow, cooldown, armor, enchantments)?,
        }
        Ok(Self {
            id: resident.id(),
            uuid,
            position: resident.position,
            rotation: resident.rotation,
            fields,
        })
    }
}

fn attribute(fields: &mut Compound, id: &str, value: f64) -> Result<(), Error> {
    let Some(Tag::List(TagType::Compound, entries)) = fields.get_mut("attributes") else {
        return Err(Error::Template("attributes"));
    };
    let entry = Compound::from([
        ("id".into(), Tag::String(id.into())),
        ("base".into(), Tag::Double(value)),
    ]);
    entries.insert(0, Tag::Compound(entry));
    Ok(())
}

fn hoglin(fields: &mut Compound, baby: bool) -> Result<(), Error> {
    fields.extend([
        ("Age".into(), Tag::Int(if baby { -24000 } else { 0 })),
        ("AgeLocked".into(), Tag::Byte(0)),
        ("ForcedAge".into(), Tag::Int(0)),
        ("InLove".into(), Tag::Int(0)),
        ("CannotBeHunted".into(), Tag::Byte(1)),
    ]);
    if baby {
        attribute(fields, "minecraft:attack_damage", 0.5)?;
    }
    Ok(())
}

fn item(id: &str) -> Tag {
    Tag::Compound(Compound::from([
        ("id".into(), Tag::String(id.into())),
        ("count".into(), Tag::Int(1)),
    ]))
}

fn memory(fields: &mut Compound, id: &str, payload: Compound) {
    let memories = Compound::from([(id.into(), Tag::Compound(payload))]);
    fields.insert(
        "Brain".into(),
        Tag::Compound(Compound::from([(
            "memories".into(),
            Tag::Compound(memories),
        )])),
    );
}

fn brute(fields: &mut Compound, at: [i32; 3]) {
    let weapon = Compound::from([("mainhand".into(), item("minecraft:golden_axe"))]);
    fields.insert("equipment".into(), Tag::Compound(weapon));
    let home = Compound::from([
        (
            "dimension".into(),
            Tag::String("minecraft:the_nether".into()),
        ),
        ("pos".into(), Tag::IntArray(at.into())),
    ]);
    memory(
        fields,
        "minecraft:home",
        Compound::from([("value".into(), Tag::Compound(home))]),
    );
}

fn piglin(
    fields: &mut Compound,
    crossbow: bool,
    cooldown: i32,
    armor: [bool; 4],
    enchantments: crabgen_java_26_4::spawn_traits::Enchantments,
) -> Result<(), Error> {
    if !(600..=2400).contains(&cooldown) {
        return Err(Error::Template("hunting cooldown"));
    }
    attribute(fields, "minecraft:movement_speed", f64::from(0.35_f32))?;
    let weapon = if crossbow {
        "minecraft:crossbow"
    } else {
        "minecraft:golden_sword"
    };
    let mut equipment = Compound::from([("mainhand".into(), item(weapon))]);
    let slots = [
        ("head", "minecraft:golden_helmet"),
        ("chest", "minecraft:golden_chestplate"),
        ("legs", "minecraft:golden_leggings"),
        ("feet", "minecraft:golden_boots"),
    ];
    for (worn, (slot, id)) in armor.into_iter().zip(slots) {
        if worn {
            equipment.insert(slot.into(), item(id));
        }
    }
    enchantments
        .apply(&mut equipment)
        .ok_or(Error::Template("piglin equipment"))?;
    fields.extend([
        ("equipment".into(), Tag::Compound(equipment)),
        ("IsBaby".into(), Tag::Byte(0)),
        ("CannotHunt".into(), Tag::Byte(1)),
        ("Inventory".into(), Tag::List(TagType::End, Vec::new())),
    ]);
    let payload = Compound::from([
        ("ttl".into(), Tag::Long(i64::from(cooldown))),
        ("value".into(), Tag::Byte(1)),
    ]);
    memory(fields, "minecraft:hunted_recently", payload);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::entities::encode;
    use crabgen_java_26_4::bastion::region_random;
    use crabgen_worldgen::random::RandomSource;
    use std::{env, fs};

    #[test]
    #[ignore = "requires CRABGEN_BASTION from BastionVectors"]
    fn stock_resident_tags() {
        let bytes = fs::read(env::var_os("CRABGEN_BASTION").unwrap()).unwrap();
        let doc = crabgen_nbt::decode(
            &bytes,
            crabgen_nbt::Limits {
                max_tags: 1_048_576,
                max_bytes: 64 * 1024 * 1024,
                ..Default::default()
            },
        )
        .unwrap();
        let mut count = 0;
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            let Some(targets) = row.get("targets").and_then(Tag::as_list) else {
                continue;
            };
            for target in targets {
                let target = target.as_compound().unwrap();
                let chunk = ["x", "z"].map(|k| target[k].as_int().unwrap());
                let mut region = region_random(row["seed"].as_long().unwrap(), chunk);
                for saved in target["residents"].as_list().unwrap() {
                    let raw = saved.as_compound().unwrap();
                    let Tag::IntArray(words) = &raw["UUID"] else {
                        panic!("missing uuid")
                    };
                    // Inputs are the separately verified pose, species and weapon.
                    let mut input = Compound::from(
                        ["id", "Pos", "Rotation"].map(|key| (key.into(), raw[key].clone())),
                    );
                    if let Some(equipment) = raw.get("equipment").and_then(Tag::as_compound) {
                        let hand =
                            Compound::from([("mainhand".into(), equipment["mainhand"].clone())]);
                        input.insert("equipment".into(), Tag::Compound(hand));
                    }
                    let resident = Resident::finalize(&input, &mut region).unwrap();
                    let record =
                        Entity::bastion(resident, words.as_slice().try_into().unwrap()).unwrap();
                    let doc = encode(chunk, vec![record]).unwrap().unwrap();
                    let entry = &doc.root["Entities"].as_list().unwrap()[0];
                    assert_eq!(entry, saved, "{chunk:?} #{count}");
                    count += 1;
                }
                assert_eq!(Tag::Long(region.next_long()), target["region"]);
            }
        }
        assert_eq!(count, 281);
    }
}
