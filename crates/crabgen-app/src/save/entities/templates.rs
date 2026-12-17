//! Entity conversion after a template or ocean ruin marker has placed its mobs.

use super::{Compound, Entity, Error, Mob, Tag, TagType};
use crabgen_java_26_4::spawn_traits::Difficulty;
use crabgen_java_26_4::template_entities::{Drowned, Weapon};
use crabgen_worldgen::random::{LegacyRandom, RandomSource};
use sha2::{Digest, Sha256};

/// Registry key of an ocean ruin drowned.
pub const DROWNED: &str = "minecraft:drowned";

/// Zombie bonuses supplied by the entity's private random stream. These
/// are independent of region draws and can differ across stock reruns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrownedAttributes {
    /// Unmodified probability of calling reinforcements.
    pub reinforcements: f64,
    /// Additive knockback resistance modifier.
    pub knockback: f64,
    /// Optional additive reinforcement and multiplied-total health bonuses.
    pub leader: Option<[f64; 2]>,
}

impl DrownedAttributes {
    /// Sample the entity's private stream at the start of
    /// `Zombie.handleAttributes` for a new normal world.
    #[must_use]
    pub fn draw(source: &mut impl RandomSource) -> Self {
        Self::draw_at(source, Difficulty::default())
    }

    /// Draw the base private bonuses for a zombie. The public explicit
    /// bonus format covers the initial day. Use [`Entity::drowned`] or
    /// [`Entity::village`] for all clock-dependent modifiers.
    #[must_use]
    pub fn draw_at(source: &mut impl RandomSource, difficulty: Difficulty) -> Self {
        ZombieBonuses::draw_at(source, difficulty).attributes
    }
}

/// Extra modifier for older worlds, alongside the public first-day inputs.
#[derive(Clone, Copy, Debug)]
pub(super) struct ZombieBonuses {
    pub(super) attributes: DrownedAttributes,
    pub(super) follow_range: Option<f64>,
}

impl From<DrownedAttributes> for ZombieBonuses {
    fn from(attributes: DrownedAttributes) -> Self {
        Self {
            attributes,
            follow_range: None,
        }
    }
}

impl ZombieBonuses {
    pub(super) fn draw_at(source: &mut impl RandomSource, difficulty: Difficulty) -> Self {
        let reinforcements = source.next_double() * f64::from(0.1_f32);
        let knockback = source.next_double() * f64::from(0.05_f32);
        let extra = source.next_double() * 1.5 * f64::from(difficulty.multiplier());
        let leader = (source.next_float() < difficulty.multiplier() * 0.05).then(|| {
            [
                source.next_double() * 0.25 + 0.5,
                source.next_double() * 3.0 + 1.0,
            ]
        });
        Self {
            attributes: DrownedAttributes {
                reinforcements,
                knockback,
                leader,
            },
            follow_range: (extra > 1.0).then_some(extra),
        }
    }

    pub(super) fn stable_for(namespace: &[u8], uuid: [i32; 4], difficulty: Difficulty) -> Self {
        let mut hash = Sha256::new();
        hash.update(namespace);
        for word in uuid {
            hash.update(word.to_be_bytes());
        }
        let bytes: [u8; 32] = hash.finalize().into();
        let seed = i64::from_be_bytes(bytes.as_chunks::<8>().0[0]);
        Self::draw_at(&mut LegacyRandom::new(seed), difficulty)
    }
}

impl Entity<'static> {
    /// Restore a transformed igloo resident from a stock template
    /// `Effect::Entity`. Keep its motion, ground state, trades and
    /// attributes while omitting obsolete template fields.
    ///
    /// # Errors
    ///
    /// Rejects unsupported residents, missing data or malformed fields.
    pub fn igloo(mut nbt: Compound, uuid: [i32; 4]) -> Result<Self, Error> {
        let id = match nbt.get("id").and_then(Tag::as_str) {
            Some("minecraft:villager") => "minecraft:villager",
            Some("minecraft:zombie_villager") => "minecraft:zombie_villager",
            _ => return Err(Error::Template("id")),
        };
        let [Tag::Double(x), Tag::Double(y), Tag::Double(z)] = nbt
            .get("Pos")
            .and_then(Tag::as_list)
            .ok_or(Error::Template("Pos"))?
        else {
            return Err(Error::Template("Pos"));
        };
        let position = [*x, *y, *z];
        let [Tag::Float(yaw), Tag::Float(pitch)] = nbt
            .get("Rotation")
            .and_then(Tag::as_list)
            .ok_or(Error::Template("Rotation"))?
        else {
            return Err(Error::Template("Rotation"));
        };
        let rotation = [*yaw, *pitch];
        let mut fields = Compound::new();
        for (key, kind) in [
            ("Motion", TagType::List),
            ("Fire", TagType::Short),
            ("OnGround", TagType::Byte),
            ("Health", TagType::Float),
            ("HurtTime", TagType::Short),
            ("DeathTime", TagType::Short),
            ("FallFlying", TagType::Byte),
            ("AbsorptionAmount", TagType::Float),
            ("CanPickUpLoot", TagType::Byte),
            ("LeftHanded", TagType::Byte),
            ("PersistenceRequired", TagType::Byte),
            ("Xp", TagType::Int),
            ("VillagerData", TagType::Compound),
            ("attributes", TagType::List),
        ] {
            let value = nbt
                .remove(key)
                .filter(|tag| tag.tag_type() == kind)
                .ok_or(Error::Template(key))?;
            fields.insert(key.to_owned(), value);
        }
        fields.extend([
            (
                "Brain".into(),
                Tag::Compound(Compound::from([(
                    "memories".into(),
                    Tag::Compound(Compound::new()),
                )])),
            ),
            ("VillagerDataFinalized".into(), Tag::Byte(1)),
            (
                "current_impulse_context_reset_grace_time".into(),
                Tag::Int(0),
            ),
        ]);
        if id == "minecraft:villager" {
            villager(&mut fields, &mut nbt)?;
        } else {
            fields.extend([
                ("IsBaby".into(), Tag::Byte(0)),
                ("CanBreakDoors".into(), Tag::Byte(0)),
                ("ConversionTime".into(), Tag::Int(-1)),
            ]);
        }
        Ok(Self {
            id,
            uuid,
            position,
            rotation,
            fields,
        })
    }

    /// Build a persistent ocean ruin drowned after its first load. Use
    /// UUID-derived private bonuses so fresh results are reproducible.
    /// For a jockey, the supplied UUID belongs to the passenger and the
    /// returned root is its chicken or zombie nautilus.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite spawn traits.
    pub fn drowned(at: [i32; 3], uuid: [i32; 4], profile: Drowned) -> Result<Self, Error> {
        let private =
            ZombieBonuses::stable_for(b"CrabGen/drowned/v1\0", uuid, profile.zombie.difficulty);
        Self::drowned_profile(at, uuid, profile, private)
    }

    /// As [`Self::drowned`] with explicit entity-private bonuses.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite or out-of-range private bonuses and nonfinite spawn traits.
    pub fn drowned_with(
        at: [i32; 3],
        uuid: [i32; 4],
        profile: Drowned,
        private: DrownedAttributes,
    ) -> Result<Self, Error> {
        Self::drowned_profile(at, uuid, profile, private.into())
    }

    pub(super) fn drowned_profile(
        at: [i32; 3],
        uuid: [i32; 4],
        profile: Drowned,
        private: ZombieBonuses,
    ) -> Result<Self, Error> {
        let [x, y, z] = at.map(f64::from);
        let mut fields = Mob {
            health: 20.0,
            follow_range: 35.0,
            traits: profile.traits,
            persistent: true,
            can_pick_up_loot: profile.zombie.can_pick_up_loot,
        }
        .fields()?;
        fields.extend([
            ("IsBaby".into(), Tag::Byte(i8::from(profile.baby))),
            (
                "CanBreakDoors".into(),
                Tag::Byte(i8::from(profile.zombie.can_break_doors)),
            ),
            ("FreezingTime".into(), Tag::Int(-1)),
            ("FrostbiteConversionTime".into(), Tag::Int(-1)),
        ]);
        let mount = profile.zombie.mount;
        if matches!(
            mount,
            Some(crabgen_java_26_4::template_entities::Mount::Chicken { .. })
        ) {
            super::riders::chicken_snapshot(&mut fields)?;
        } else {
            zombie_attributes(&mut fields, private)?;
            drowned_equipment(&mut fields, profile)?;
        }
        super::riders::finish(
            Self {
                id: DROWNED,
                uuid,
                position: [x + 0.5, y, z + 0.5],
                rotation: [0.0; 2],
                fields,
            },
            mount,
        )
    }
}

fn drowned_equipment(fields: &mut Compound, profile: Drowned) -> Result<(), Error> {
    let mut equipment = Compound::new();
    if let Some(weapon) = profile.weapon {
        let item = match weapon {
            Weapon::FishingRod => "minecraft:fishing_rod",
            Weapon::Trident => "minecraft:trident",
        };
        equipment.insert("mainhand".into(), stack(item));
    }
    profile
        .zombie
        .enchantments
        .apply(&mut equipment)
        .ok_or(Error::Template("drowned equipment"))?;
    if profile.shell {
        equipment.insert("offhand".into(), stack("minecraft:nautilus_shell"));
        fields.insert(
            "drop_chances".into(),
            Tag::Compound(Compound::from([("offhand".into(), Tag::Float(2.0))])),
        );
    }
    if !equipment.is_empty() {
        fields.insert("equipment".into(), Tag::Compound(equipment));
    }
    Ok(())
}

pub(super) fn stack(id: &str) -> Tag {
    Tag::Compound(Compound::from([
        ("count".into(), Tag::Int(1)),
        ("id".into(), Tag::String(id.into())),
    ]))
}

fn extend_range(entries: &mut [Tag], amount: f64) -> Result<(), Error> {
    for entry in entries {
        let Tag::Compound(attribute) = entry else {
            continue;
        };
        if attribute.get("id").and_then(Tag::as_str) == Some("minecraft:follow_range") {
            let Some(Tag::List(TagType::Compound, modifiers)) = attribute.get_mut("modifiers")
            else {
                return Err(Error::Mob("follow_range.modifiers"));
            };
            modifiers.push(Tag::Compound(Compound::from([
                (
                    "id".into(),
                    Tag::String("minecraft:zombie_random_spawn_bonus".into()),
                ),
                ("amount".into(), Tag::Double(amount)),
                (
                    "operation".into(),
                    Tag::String("add_multiplied_total".into()),
                ),
            ])));
            return Ok(());
        }
    }
    Err(Error::Mob("follow_range"))
}

pub(super) fn zombie_attributes(
    fields: &mut Compound,
    bonuses: ZombieBonuses,
) -> Result<(), Error> {
    let Some(Tag::List(_, entries)) = fields.get_mut("attributes") else {
        return Err(Error::Mob("attributes"));
    };
    if let Some(amount) = bonuses.follow_range {
        extend_range(entries, amount)?;
    }
    let private = bonuses.attributes;
    if !(0.0..f64::from(0.1_f32)).contains(&private.reinforcements)
        || !(0.0..f64::from(0.05_f32)).contains(&private.knockback)
    {
        return Err(Error::Mob("zombie attributes"));
    }
    let base = |id: &str, amount| {
        Compound::from([
            ("id".into(), Tag::String(id.into())),
            ("base".into(), Tag::Double(amount)),
        ])
    };
    let modifier = Tag::Compound(Compound::from([
        (
            "id".into(),
            Tag::String("minecraft:random_spawn_bonus".into()),
        ),
        ("amount".into(), Tag::Double(private.knockback)),
        ("operation".into(), Tag::String("add_value".into())),
    ]));
    let mut knockback = base("minecraft:knockback_resistance", 0.0);
    knockback.insert(
        "modifiers".into(),
        Tag::List(TagType::Compound, vec![modifier]),
    );
    let mut rate = base("minecraft:spawn_reinforcements", private.reinforcements);
    if let Some([reinforce, health]) = private.leader {
        if !(0.5..0.75).contains(&reinforce) || !(1.0..4.0).contains(&health) {
            return Err(Error::Mob("leader bonus"));
        }
        let modifiers = |value, operation: &str| {
            Tag::List(
                TagType::Compound,
                vec![Tag::Compound(Compound::from([
                    (
                        "id".into(),
                        Tag::String("minecraft:leader_zombie_bonus".into()),
                    ),
                    ("amount".into(), Tag::Double(value)),
                    ("operation".into(), Tag::String(operation.into())),
                ]))],
            )
        };
        rate.insert("modifiers".into(), modifiers(reinforce, "add_value"));
        let mut maximum = base("minecraft:max_health", 20.);
        maximum.insert(
            "modifiers".into(),
            modifiers(health, "add_multiplied_total"),
        );
        entries.push(Tag::Compound(maximum));
    }
    entries.insert(0, Tag::Compound(rate));
    entries.push(Tag::Compound(knockback));
    // Loading a saved zombie touches the speed attribute even for adults.
    entries.push(Tag::Compound(base(
        "minecraft:movement_speed",
        f64::from(0.23_f32),
    )));
    if let Some([_, health]) = private.leader {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Java stores the final health as a float"
        )]
        let value = (20.0 * (1. + health)) as f32;
        fields.insert("Health".into(), Tag::Float(value));
        fields.insert("CanBreakDoors".into(), Tag::Byte(1));
    }
    Ok(())
}

fn villager(fields: &mut Compound, nbt: &mut Compound) -> Result<(), Error> {
    let Some(Tag::Compound(mut offers)) = nbt.remove("Offers") else {
        return Err(Error::Template("Offers"));
    };
    let Some(Tag::List(TagType::Compound, recipes)) = offers.get_mut("Recipes") else {
        return Err(Error::Template("Recipes"));
    };
    for recipe in recipes {
        let Tag::Compound(recipe) = recipe else {
            return Err(Error::Template("recipe"));
        };
        if recipe.get("uses") == Some(&Tag::Int(0)) {
            recipe.remove("uses");
        }
        if recipe.get("rewardExp") == Some(&Tag::Byte(1)) {
            recipe.remove("rewardExp");
        }
    }
    fields.extend([
        ("Age".into(), Tag::Int(0)),
        ("AgeLocked".into(), Tag::Byte(0)),
        ("ForcedAge".into(), Tag::Int(0)),
        ("FoodLevel".into(), Tag::Byte(0)),
        ("Gossips".into(), Tag::List(TagType::End, vec![])),
        ("Inventory".into(), Tag::List(TagType::End, vec![])),
        ("LastGossipDecay".into(), Tag::Long(0)),
        ("LastRestock".into(), Tag::Long(0)),
        ("RestocksToday".into(), Tag::Int(0)),
        ("Offers".into(), Tag::Compound(offers)),
    ]);
    Ok(())
}

/// Igloo and village residents retain their template motion and ground flags.
pub(super) fn base(id: &str, fields: &mut Compound) -> Result<[Tag; 3], Error> {
    if !matches!(
        id,
        "minecraft:villager"
            | "minecraft:zombie_villager"
            | "minecraft:cat"
            | "minecraft:horse"
            | "minecraft:sheep"
            | "minecraft:cow"
            | "minecraft:pig"
            | "minecraft:hoglin"
            | "minecraft:piglin"
            | "minecraft:piglin_brute"
            | "minecraft:iron_golem"
            | "minecraft:allay"
            | "minecraft:armor_stand"
    ) || !fields.contains_key("Motion")
    {
        return Ok([
            Tag::List(TagType::Double, vec![Tag::Double(0.0); 3]),
            Tag::Short(0),
            Tag::Byte(0),
        ]);
    }
    let motion = fields.remove("Motion").ok_or(Error::Template("Motion"))?;
    if !matches!(&motion,Tag::List(TagType::Double,values) if values.len()==3 && values.iter().all(|v|matches!(v,Tag::Double(n) if n.is_finite())))
    {
        return Err(Error::Template("Motion"));
    }
    let Some(fire @ Tag::Short(_)) = fields.remove("Fire") else {
        return Err(Error::Template("Fire"));
    };
    let Some(ground @ Tag::Byte(0 | 1)) = fields.remove("OnGround") else {
        return Err(Error::Template("OnGround"));
    };
    Ok([motion, fire, ground])
}
