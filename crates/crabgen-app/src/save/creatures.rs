//! Initial Overworld passive creatures in the separate 26.4 entity store.
//!
//! The generation provider chooses all seed-derived traits before calling
//! this adapter. UUIDs and entity-local timers are reproducible replacements
//! for vanilla fields which vary between fresh runs.
//!
//! ```
//! use crabgen_app::save::{creatures, entities};
//! use crabgen_java_26_4::population_rules::Resident;
//!
//! fn encode(seed: i64, at: [i32; 2], residents: &[Resident])
//!     -> Result<Option<crabgen_nbt::Document>, entities::Error>
//! {
//!     let initial = creatures::entities(seed, residents)?;
//!     entities::encode(at, initial)
//! }
//! assert!(encode(12345, [0, 0], &[])?.is_none());
//! # Ok::<(), entities::Error>(())
//! ```

use super::entities::{Entity, Error, Mob, stable_uuid};
use crate::profile::Dimension;
use crabgen_java_26_4::{
    population::Creature,
    population_rules::{Appearance, Resident},
};
use crabgen_nbt::{Compound, Tag, TagType};
use std::collections::BTreeMap;

mod profiles;
#[cfg(test)]
mod tests;

/// Convert one chunk's complete ordered initial population to fresh entities.
/// Preserve order and distinguish creatures sharing a block and type. Append
/// these to any structure entities before calling [`super::entities::encode`].
///
/// # Errors
///
/// Rejects unsupported species, mismatched appearance fields, invalid mob
/// data or more than `u32::MAX` occurrences at a single position and type.
pub fn entities(seed: i64, residents: &[Resident]) -> Result<Vec<Entity<'static>>, Error> {
    let mut ordinals = BTreeMap::new();
    let mut result = Vec::with_capacity(residents.len());
    for resident in residents {
        let candidate = resident.request.candidate;
        let id = candidate.group.creature.id();
        let at = candidate.rule_block;
        let ordinal = ordinals.entry((id, at)).or_insert(0_u32);
        let uuid = stable_uuid(seed, Dimension::Overworld, at, id, *ordinal);
        *ordinal = ordinal
            .checked_add(1)
            .ok_or(Error::Count(residents.len()))?;
        result.push(Entity {
            id,
            uuid,
            position: candidate.position,
            rotation: [resident.request.yaw, 0.0],
            fields: fields(resident, uuid)?,
        });
    }
    Ok(result)
}

// Both constructor timers draw 6000 + nextInt(6000) from an entity's
// private source. Derive a stable replacement without advancing either
// the region or the initial population placement stream.
pub(super) fn timer(uuid: [i32; 4]) -> Tag {
    Tag::Int(6000 + uuid[3].rem_euclid(6000))
}

fn living(resident: &Resident) -> Result<Compound, Error> {
    let kind = resident.request.candidate.group.creature;
    let (health, follow_range) = match kind {
        Creature::Armadillo => (12., 16.),
        Creature::Chicken => (4., 16.),
        Creature::Cow | Creature::Pig => (10., 16.),
        Creature::Fox => (10., 32.),
        Creature::PolarBear => (30., 20.),
        Creature::Rabbit => (3., 16.),
        Creature::Sheep | Creature::Wolf => (8., 16.),
        _ => (profiles::health(kind, resident.appearance)?, 16.0),
    };
    let mut fields = Mob {
        health,
        follow_range,
        traits: resident.traits,
        persistent: false,
        can_pick_up_loot: matches!(kind, Creature::Fox | Creature::Panda),
    }
    .fields()?;
    if !matches!(kind, Creature::Frog | Creature::Parrot) {
        fields.insert("Age".into(), Tag::Int(resident.age));
        fields.insert("AgeLocked".into(), Tag::Byte(0));
        fields.insert("ForcedAge".into(), Tag::Int(0));
    }
    fields.insert("InLove".into(), Tag::Int(0));
    Ok(fields)
}

fn fields(resident: &Resident, uuid: [i32; 4]) -> Result<Compound, Error> {
    let kind = resident.request.candidate.group.creature;
    let mut fields = living(resident)?;
    match (kind, resident.appearance) {
        (Creature::Armadillo, Appearance::Plain) => {
            fields.insert("state".into(), Tag::String("idle".into()));
            fields.insert("scute_time".into(), timer(uuid));
        }
        (Creature::PolarBear, Appearance::Plain) => {
            fields.insert("anger_end_time".into(), Tag::Long(0));
        }
        (
            Creature::Cow | Creature::Chicken | Creature::Pig,
            Appearance::Farm { variant, sound },
        ) => {
            variants(&mut fields, variant, sound);
            if kind == Creature::Chicken {
                fields.insert("EggLayTime".into(), timer(uuid));
                fields.insert("IsChickenJockey".into(), Tag::Byte(0));
            }
            if kind == Creature::Pig {
                fields.insert(
                    "item_based_steering".into(),
                    Tag::Compound(Compound::from([
                        ("boost_time".into(), Tag::Int(0)),
                        ("boost_time_total".into(), Tag::Int(0)),
                        ("boosting".into(), Tag::Byte(0)),
                    ])),
                );
            }
        }
        (Creature::Wolf, Appearance::Wolf { variant, sound }) => {
            variants(&mut fields, variant, sound);
            attribute(&mut fields, "minecraft:max_health", 8.)?;
            fields.insert("anger_end_time".into(), Tag::Long(-1));
            fields.insert("CollarColor".into(), Tag::Byte(14));
            fields.insert("Sitting".into(), Tag::Byte(0));
        }
        (
            Creature::Sheep,
            Appearance::Sheep {
                color: color @ 0..=15,
            },
        ) => {
            fields.insert("Color".into(), Tag::Byte(color.cast_signed()));
            fields.insert("Sheared".into(), Tag::Byte(0));
        }
        (
            Creature::Fox,
            Appearance::Fox {
                kind: fox_type,
                held,
            },
        ) => fox(&mut fields, fox_type, held),
        (Creature::Rabbit, Appearance::Rabbit { kind: coat @ 0..=5 }) => {
            fields.insert("RabbitType".into(), Tag::Int(coat));
            fields.insert("MoreCarrotTicks".into(), Tag::Int(0));
            attribute(&mut fields, "minecraft:attack_damage", 3.)?;
        }
        _ => profiles::fields(resident, &mut fields)?,
    }
    Ok(fields)
}

fn variants(fields: &mut Compound, variant: &str, sound: &str) {
    fields.insert("variant".into(), Tag::String(variant.into()));
    fields.insert("sound_variant".into(), Tag::String(sound.into()));
}

fn attribute(fields: &mut Compound, id: &str, base: f64) -> Result<(), Error> {
    let Some(Tag::List(TagType::Compound, entries)) = fields.get_mut("attributes") else {
        return Err(Error::Mob("attributes"));
    };
    entries.insert(
        0,
        Tag::Compound(Compound::from([
            ("id".into(), Tag::String(id.into())),
            ("base".into(), Tag::Double(base)),
        ])),
    );
    Ok(())
}

fn fox(fields: &mut Compound, kind: &str, held: Option<&str>) {
    fields.insert("Type".into(), Tag::String(kind.into()));
    fields.insert("Crouching".into(), Tag::Byte(0));
    fields.insert("Sitting".into(), Tag::Byte(0));
    fields.insert("Sleeping".into(), Tag::Byte(0));
    fields.insert("Trusted".into(), Tag::List(TagType::End, Vec::new()));
    if let Some(item) = held {
        let stack = Tag::Compound(Compound::from([
            ("id".into(), Tag::String(item.into())),
            ("count".into(), Tag::Int(1)),
        ]));
        fields.insert(
            "equipment".into(),
            Tag::Compound(Compound::from([("mainhand".into(), stack)])),
        );
    }
}
