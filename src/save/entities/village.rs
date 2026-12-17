//! Full-chunk records for finalized village and outpost residents.

use super::{
    Compound, Entity, Error, Mob, Tag, TagType,
    settlement::placement,
    templates::{ZombieBonuses, stack, zombie_attributes},
};
use crabgen_java_26_4::{
    population_rules::Appearance,
    template_entities::{self, Resident, VillageProfile},
};

impl Entity<'static> {
    /// Encode a village or outpost resident after the first load. Preserve the
    /// template's motion, ground flags, equipment and non-random attributes.
    /// Zombie villagers receive reproducible UUID-derived private attributes.
    /// A mounted resident is returned as its chicken with a passenger.
    ///
    /// # Errors
    ///
    /// Rejects unrecognized or inconsistent template data.
    pub fn village(resident: &Resident, uuid: [i32; 4]) -> Result<Self, Error> {
        let private = match resident.profile() {
            VillageProfile::Zombie { zombie, .. } => Some(ZombieBonuses::stable_for(
                b"CrabGen/zombie_villager/v1\0",
                uuid,
                zombie.difficulty,
            )),
            _ => None,
        };
        village(resident, uuid, private)
    }
}

pub(super) fn village(
    resident: &Resident,
    uuid: [i32; 4],
    private: Option<impl Into<ZombieBonuses>>,
) -> Result<Entity<'static>, Error> {
    let mut source = resident.source().clone();
    let id = resident.id();
    source.remove("id");
    let (position, rotation) = placement(&mut source)?;
    let mut fields = match resident.profile() {
        VillageProfile::Camel => camel(resident)?,
        _ => common(resident, &mut source)?,
    };
    match resident.profile() {
        VillageProfile::Villager => villager(&mut fields, &mut source)?,
        VillageProfile::Zombie {
            baby,
            main_hand,
            zombie: flags,
        } => {
            zombie(
                &mut fields,
                &mut source,
                baby,
                main_hand,
                private.map(Into::into),
                flags,
            )?;
        }
        VillageProfile::IronGolem => {
            keep(&mut source, &mut fields, "PlayerCreated", TagType::Byte)?;
            fields.insert("anger_end_time".into(), Tag::Long(-1));
        }
        VillageProfile::Allay => {
            if source.remove("Brain").as_ref() != fields.get("Brain") {
                return Err(Error::Template("Brain"));
            }
            fields.extend([
                ("DuplicationCooldown".into(), Tag::Long(0)),
                ("Inventory".into(), Tag::List(TagType::End, vec![])),
                ("listener".into(), template_entities::empty_listener()),
            ]);
        }
        VillageProfile::ArmorStand => armor_stand(&mut fields, &mut source)?,
        VillageProfile::Camel => (),
        profile => animal(id, &mut fields, &mut source, profile)?,
    }
    if !source.is_empty() {
        return Err(Error::Template("unexpected village payload"));
    }
    let mount = match resident.profile() {
        VillageProfile::Zombie { zombie, .. } => zombie.mount,
        _ => None,
    };
    super::riders::finish(
        Entity {
            id,
            uuid,
            position,
            rotation,
            fields,
        },
        mount,
    )
}

fn keep(
    source: &mut Compound,
    fields: &mut Compound,
    key: &'static str,
    kind: TagType,
) -> Result<(), Error> {
    let tag = source
        .remove(key)
        .filter(|tag| tag.tag_type() == kind)
        .ok_or(Error::Template(key))?;
    fields.insert(key.into(), tag);
    Ok(())
}

fn common(resident: &Resident, source: &mut Compound) -> Result<Compound, Error> {
    legacy(source)?;
    if resident.profile() != VillageProfile::Allay
        && source.remove("Dimension") != Some(Tag::Int(0))
    {
        return Err(Error::Template("Dimension"));
    }
    let mut fields = Compound::from([
        (
            "Brain".into(),
            Tag::Compound(Compound::from([(
                "memories".into(),
                Tag::Compound(Compound::new()),
            )])),
        ),
        (
            "current_impulse_context_reset_grace_time".into(),
            Tag::Int(0),
        ),
    ]);
    for (key, kind) in [
        ("Motion", TagType::List),
        ("Fire", TagType::Short),
        ("OnGround", TagType::Byte),
        ("Health", TagType::Float),
        ("HurtTime", TagType::Short),
        ("DeathTime", TagType::Short),
        ("FallFlying", TagType::Byte),
        ("AbsorptionAmount", TagType::Float),
    ] {
        keep(source, &mut fields, key, kind)?;
    }
    let Some(Tag::List(_, mut attributes)) = source.remove("attributes") else {
        return Err(Error::Template("attributes"));
    };
    if let Some(traits) = resident.traits() {
        keep(source, &mut fields, "CanPickUpLoot", TagType::Byte)?;
        keep(source, &mut fields, "PersistenceRequired", TagType::Byte)?;
        keep(source, &mut fields, "LeftHanded", TagType::Byte)?;
        fields.insert("LeftHanded".into(), Tag::Byte(i8::from(traits.left_handed)));
        let range = if matches!(resident.profile(), VillageProfile::Zombie { .. }) {
            35.0
        } else {
            16.0
        };
        let follow = super::follow_range(range, traits.bonus)?;
        if attributes.is_empty() {
            attributes.push(follow);
        } else {
            *attribute(&mut attributes, "minecraft:follow_range")? = follow;
        }
    }
    fields.insert(
        "attributes".into(),
        Tag::List(TagType::Compound, attributes),
    );
    Ok(fields)
}

fn legacy(source: &mut Compound) -> Result<(), Error> {
    for (key, expected) in [
        ("Air", Tag::Short(300)),
        ("Invulnerable", Tag::Byte(0)),
        ("fall_distance", Tag::Double(0.0)),
        ("PortalCooldown", Tag::Int(0)),
        ("HurtByTimestamp", Tag::Int(0)),
    ] {
        if source.remove(key) != Some(expected) {
            return Err(Error::Template(key));
        }
    }
    if source
        .remove("Leashed")
        .is_some_and(|tag| tag != Tag::Byte(0))
    {
        return Err(Error::Template("Leashed"));
    }
    // The converted equipment component is authoritative in the stock templates.
    for (key, n) in [("ArmorItems", 4), ("HandItems", 2)] {
        let Some(Tag::List(TagType::Compound, items)) = source.remove(key) else {
            return Err(Error::Template(key));
        };
        if items.len() != n
            || items.iter().any(|item| {
                !item.as_compound().is_some_and(Compound::is_empty)
                    && !source
                        .get("equipment")
                        .and_then(Tag::as_compound)
                        .is_some_and(|eq| eq.values().any(|v| v == item))
            })
        {
            return Err(Error::Template(key));
        }
    }
    Ok(())
}

fn attribute<'a>(attributes: &'a mut [Tag], id: &'static str) -> Result<&'a mut Tag, Error> {
    attributes
        .iter_mut()
        .find(|entry| {
            entry
                .as_compound()
                .and_then(|a| a.get("id"))
                .and_then(Tag::as_str)
                == Some(id)
        })
        .ok_or(Error::Template(id))
}

fn armor_stand(fields: &mut Compound, source: &mut Compound) -> Result<(), Error> {
    for (key, kind) in [
        ("ShowArms", TagType::Byte),
        ("DisabledSlots", TagType::Int),
        ("Pose", TagType::Compound),
        ("Invisible", TagType::Byte),
        ("Small", TagType::Byte),
        ("equipment", TagType::Compound),
        ("NoBasePlate", TagType::Byte),
    ] {
        keep(source, fields, key, kind)?;
    }
    Ok(())
}

fn villager(fields: &mut Compound, source: &mut Compound) -> Result<(), Error> {
    for (key, kind) in [
        ("Age", TagType::Int),
        ("ForcedAge", TagType::Int),
        ("Xp", TagType::Int),
        ("VillagerData", TagType::Compound),
        ("Gossips", TagType::List),
        ("Inventory", TagType::List),
    ] {
        keep(source, fields, key, kind)?;
    }
    // Historical lowercase keys are not read by the current villager codec.
    source.remove("food_level");
    source.remove("lastRestock");
    fields.extend([
        ("AgeLocked".into(), Tag::Byte(0)),
        ("VillagerDataFinalized".into(), Tag::Byte(1)),
        (
            "FoodLevel".into(),
            source.remove("FoodLevel").unwrap_or(Tag::Byte(0)),
        ),
        ("LastGossipDecay".into(), Tag::Long(0)),
        (
            "LastRestock".into(),
            source.remove("LastRestock").unwrap_or(Tag::Long(0)),
        ),
        ("RestocksToday".into(), Tag::Int(0)),
    ]);
    Ok(())
}

fn zombie(
    fields: &mut Compound,
    source: &mut Compound,
    baby: bool,
    main_hand: Option<&str>,
    private: Option<ZombieBonuses>,
    flags: crabgen_java_26_4::template_entities::ZombieTraits,
) -> Result<(), Error> {
    for (key, kind) in [
        ("Xp", TagType::Int),
        ("VillagerData", TagType::Compound),
        ("Gossips", TagType::List),
    ] {
        keep(source, fields, key, kind)?;
    }
    for key in ["Age", "ForcedAge", "food_level", "lastRestock", "Inventory"] {
        source.remove(key);
    }
    fields.extend([
        ("VillagerDataFinalized".into(), Tag::Byte(1)),
        (
            "CanPickUpLoot".into(),
            Tag::Byte(i8::from(flags.can_pick_up_loot)),
        ),
        ("IsBaby".into(), Tag::Byte(i8::from(baby))),
        (
            "CanBreakDoors".into(),
            Tag::Byte(i8::from(flags.can_break_doors)),
        ),
        ("ConversionTime".into(), Tag::Int(-1)),
    ]);
    if flags.mount.is_some() {
        return super::riders::chicken_snapshot(fields);
    }
    zombie_attributes(
        fields,
        private.ok_or(Error::Template("private zombie rolls"))?,
    )?;
    let mut equipment = Compound::new();
    if let Some(item) = main_hand {
        equipment.insert("mainhand".into(), stack(item));
    }
    if let Some(armor) = flags.armor {
        armor.equip(&mut equipment);
    }
    flags
        .enchantments
        .apply(&mut equipment)
        .ok_or(Error::Template("village equipment"))?;
    if !equipment.is_empty() {
        fields.insert("equipment".into(), Tag::Compound(equipment));
    }
    Ok(())
}

fn camel(resident: &Resident) -> Result<Compound, Error> {
    let mut fields = Mob {
        health: 32.0,
        follow_range: 16.0,
        traits: resident.traits().ok_or(Error::Template("camel traits"))?,
        persistent: false,
        can_pick_up_loot: false,
    }
    .fields()?;
    fields.extend([
        ("Age".into(), Tag::Int(0)),
        ("AgeLocked".into(), Tag::Byte(0)),
        ("ForcedAge".into(), Tag::Int(0)),
        ("InLove".into(), Tag::Int(0)),
        ("Bred".into(), Tag::Byte(0)),
        ("EatingHaystack".into(), Tag::Byte(0)),
        ("Tame".into(), Tag::Byte(1)),
        ("Temper".into(), Tag::Int(0)),
        ("LastPoseTick".into(), Tag::Long(0)),
    ]);
    Ok(fields)
}

fn animal(
    id: &str,
    fields: &mut Compound,
    source: &mut Compound,
    profile: VillageProfile,
) -> Result<(), Error> {
    for key in ["Age", "ForcedAge", "InLove"] {
        keep(source, fields, key, TagType::Int)?;
    }
    fields.insert("AgeLocked".into(), Tag::Byte(0));
    match profile {
        VillageProfile::Cat { variant, sound }
        | VillageProfile::Animal(Appearance::Farm { variant, sound }) => {
            if id == "minecraft:cat" {
                for key in ["CatType", "OwnerUUID", "variant"] {
                    source.remove(key);
                }
                for key in ["Sitting", "CollarColor"] {
                    keep(source, fields, key, TagType::Byte)?;
                }
            }
            if id == "minecraft:pig" {
                fields.insert(
                    "item_based_steering".into(),
                    Tag::Compound(Compound::from([
                        ("boost_time".into(), Tag::Int(0)),
                        ("boost_time_total".into(), Tag::Int(0)),
                        ("boosting".into(), Tag::Byte(0)),
                    ])),
                );
            }
            fields.insert("variant".into(), Tag::String(variant.into()));
            fields.insert("sound_variant".into(), Tag::String(sound.into()));
        }
        VillageProfile::Animal(Appearance::Sheep { color }) => {
            keep(source, fields, "Sheared", TagType::Byte)?;
            source.remove("Color");
            fields.insert("Color".into(), Tag::Byte(color.cast_signed()));
        }
        VillageProfile::Horse {
            variant,
            health,
            speed,
            jump,
        } => {
            for key in ["Tame", "Bred", "EatingHaystack"] {
                keep(source, fields, key, TagType::Byte)?;
            }
            keep(source, fields, "Temper", TagType::Int)?;
            source.remove("Variant");
            fields.insert("Variant".into(), Tag::Int(variant));
            let Some(Tag::Float(current)) = fields.get_mut("Health") else {
                return Err(Error::Template("Health"));
            };
            *current = current.min(f32::from(health));
            let Some(Tag::List(_, attributes)) = fields.get_mut("attributes") else {
                return Err(Error::Template("attributes"));
            };
            for (key, value) in [
                ("minecraft:max_health", f64::from(health)),
                ("minecraft:movement_speed", speed),
                ("minecraft:jump_strength", jump),
            ] {
                let Tag::Compound(entry) = attribute(attributes, key)? else {
                    return Err(Error::Template(key));
                };
                entry.insert("base".into(), Tag::Double(value));
            }
        }
        _ => return Err(Error::Template("unsupported village profile")),
    }
    Ok(())
}
