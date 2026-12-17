//! Mounted structure residents. A protochunk receives a single root at
//! vehicle creation time and ignores subsequent additions of its passenger.

use super::{Compound, Entity, Error, Mob, Tag, TagType, entry, uuid_words};
use crabgen_java_26_4::template_entities::Mount;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(super) fn register(
    passengers: &Tag,
    seen: &mut BTreeSet<[i32; 4]>,
    index: usize,
) -> Result<(), Error> {
    let invalid = |reason| Error::Entry { index, reason };
    let mut pending = vec![passengers];
    while let Some(group) = pending.pop() {
        for child in group.as_list().ok_or_else(|| invalid("passenger list"))? {
            let fields = child.as_compound().ok_or_else(|| invalid("passenger"))?;
            let Some(Tag::IntArray(words)) = fields.get("UUID") else {
                return Err(invalid("passenger UUID"));
            };
            let id = words
                .as_slice()
                .try_into()
                .map_err(|_| invalid("passenger UUID"))?;
            if !seen.insert(id) {
                return Err(invalid("duplicate UUID"));
            }
            if seen.len() > super::Limits::default().max_tags / 20 {
                return Err(Error::Count(seen.len()));
            }
            if let Some(more) = fields.get("Passengers") {
                pending.push(more);
            }
        }
    }
    Ok(())
}

/// Derive a separate vehicle identity from the already unique rider UUID.
pub(super) fn vehicle_uuid(rider: [i32; 4], id: &str) -> [i32; 4] {
    let mut hash = Sha256::new();
    hash.update(b"CrabGen/vehicle/v1\0");
    for word in rider {
        hash.update(word.to_be_bytes());
    }
    hash.update(id.as_bytes());
    uuid_words(hash.finalize().into())
}

pub(super) fn chicken_snapshot(fields: &mut Compound) -> Result<(), Error> {
    // Door breaking, equipment and private attributes are rolled after
    // the chicken was saved. Reloading an infant touches movement speed.
    fields.insert("CanBreakDoors".into(), Tag::Byte(0));
    let Some(Tag::List(_, attributes)) = fields.get_mut("attributes") else {
        return Err(Error::Mob("attributes"));
    };
    attributes.push(Tag::Compound(Compound::from([
        ("id".into(), Tag::String("minecraft:movement_speed".into())),
        ("base".into(), Tag::Double(f64::from(0.23_f32))),
    ])));
    Ok(())
}

pub(super) fn finish(
    rider: Entity<'static>,
    mount: Option<Mount>,
) -> Result<Entity<'static>, Error> {
    let Some(mount) = mount else {
        return Ok(rider);
    };
    let id = mount.id();
    let uuid = vehicle_uuid(rider.uuid, id);
    let (health, traits, persistent) = match mount {
        Mount::Chicken { traits, .. } => (4., traits, false),
        Mount::Nautilus { traits, .. } => (15., traits, true),
    };
    let mut fields = Mob {
        health,
        traits,
        persistent,
        follow_range: 16.,
        can_pick_up_loot: false,
    }
    .fields()?;
    fields.insert("InLove".into(), Tag::Int(0));
    match mount {
        Mount::Chicken { variant, sound, .. } => {
            fields.extend([
                ("Age".into(), Tag::Int(0)),
                ("AgeLocked".into(), Tag::Byte(0)),
                ("ForcedAge".into(), Tag::Int(0)),
                ("IsChickenJockey".into(), Tag::Byte(1)),
                ("EggLayTime".into(), crate::save::creatures::timer(uuid)),
                ("variant".into(), Tag::String(variant.into())),
                ("sound_variant".into(), Tag::String(sound.into())),
            ]);
        }
        Mount::Nautilus {
            variant, cooldown, ..
        } => {
            let timer = Compound::from([("value".into(), Tag::Int(cooldown))]);
            let memories = Compound::from([(
                "minecraft:attack_target_cooldown".into(),
                Tag::Compound(timer),
            )]);
            let brain = Compound::from([("memories".into(), Tag::Compound(memories))]);
            fields.extend([
                ("Sitting".into(), Tag::Byte(0)),
                ("variant".into(), Tag::String(variant.into())),
                ("Brain".into(), Tag::Compound(brain)),
            ]);
        }
    }
    let position = rider.position;
    let rotation = [rider.rotation[0], 0.];
    fields.insert(
        "Passengers".into(),
        Tag::List(TagType::Compound, vec![entry(rider, 0)?]),
    );
    Ok(Entity {
        id,
        uuid,
        position,
        rotation,
        fields,
    })
}
