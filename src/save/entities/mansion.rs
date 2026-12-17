//! Fresh, persistent residents created by mansion data markers.

use super::{Compound, Entity, Error, Mob, Tag, TagType, templates::stack};
use crabgen_java_26_4::{mansion_blocks::Resident, template_entities};

impl Entity<'static> {
    /// Encode a finalized mansion resident at its marker's horizontal center.
    /// Use a distinct UUID for each member of an allay group.
    ///
    /// # Errors
    /// Rejects invalid spawn traits.
    pub fn mansion(at: [i32; 3], profile: Resident, uuid: [i32; 4]) -> Result<Self, Error> {
        let allay = matches!(profile, Resident::Allay(_));
        let mut fields = Mob {
            health: if allay { 20.0 } else { 24.0 },
            follow_range: if allay { 16.0 } else { 12.0 },
            traits: profile.traits(),
            persistent: true,
            can_pick_up_loot: false,
        }
        .fields()?;
        if allay {
            fields.extend([
                ("DuplicationCooldown".into(), Tag::Long(0)),
                ("Inventory".into(), Tag::List(TagType::End, vec![])),
                ("listener".into(), template_entities::empty_listener()),
            ]);
        } else {
            fields.extend([
                ("CanJoinRaid".into(), Tag::Byte(1)),
                ("PatrolLeader".into(), Tag::Byte(0)),
                ("Patrolling".into(), Tag::Byte(0)),
                ("Wave".into(), Tag::Int(0)),
            ]);
            if let Resident::Vindicator(_, enchantments) = profile {
                let mut equipment =
                    Compound::from([("mainhand".into(), stack("minecraft:iron_axe"))]);
                enchantments
                    .apply(&mut equipment)
                    .ok_or(Error::Template("vindicator equipment"))?;
                fields.insert("equipment".into(), Tag::Compound(equipment));
            } else {
                fields.insert("SpellTicks".into(), Tag::Int(0));
            }
        }
        let [x, y, z] = at.map(f64::from);
        Ok(Self {
            id: profile.id(),
            uuid,
            position: [x + 0.5, y, z + 0.5],
            rotation: [0.0; 2],
            fields,
        })
    }
}
