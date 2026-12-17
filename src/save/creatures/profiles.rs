//! Additional initial population profiles outside the two pilot squares.

use super::{Appearance, Compound, Creature, Error, Resident, Tag, attribute};
use crabgen_java_26_4::population_rules::{Gene, Horn, Horse};

pub(super) fn health(kind: Creature, appearance: Appearance) -> Result<f32, Error> {
    match (kind, appearance) {
        (Creature::Camel, Appearance::Plain) => Ok(32.0),
        (
            Creature::Horse,
            Appearance::Horse(Horse {
                health: health @ 15..=30,
                ..
            }),
        )
        | (
            Creature::Donkey,
            Appearance::Donkey {
                health: health @ 15..=30,
            },
        )
        | (
            Creature::Llama,
            Appearance::Llama {
                health: health @ 15..=30,
                ..
            },
        ) => Ok(f32::from(health)),
        (Creature::Frog, Appearance::Frog { .. })
        | (Creature::Goat, Appearance::Goat { .. })
        | (Creature::Mooshroom, Appearance::Plain)
        | (
            Creature::Panda,
            Appearance::Panda {
                main: Gene::Weak,
                hidden: Gene::Weak,
            },
        ) => Ok(10.0),
        (Creature::Panda, Appearance::Panda { .. }) => Ok(20.0),
        (Creature::Parrot, Appearance::Parrot { .. }) => Ok(6.0),
        (Creature::Turtle, Appearance::Plain) => Ok(30.0),
        _ => Err(Error::Mob("creature type or appearance")),
    }
}

pub(super) fn fields(resident: &Resident, fields: &mut Compound) -> Result<(), Error> {
    let kind = resident.request.candidate.group.creature;
    match (kind, resident.appearance) {
        (Creature::Camel | Creature::Donkey | Creature::Llama | Creature::Horse, appearance) => {
            equine(kind, appearance, fields)?;
        }
        (
            Creature::Frog,
            Appearance::Frog {
                variant,
                jump: jump @ 100..=140,
            },
        ) if matches!(
            variant,
            "minecraft:temperate" | "minecraft:cold" | "minecraft:warm"
        ) =>
        {
            fields.insert("variant".into(), Tag::String(variant.into()));
            fields.insert("Brain".into(), brain(jump, None));
        }
        (
            Creature::Goat,
            Appearance::Goat {
                jump: jump @ 600..=1200,
                ram: ram @ 600..=6000,
                screaming,
                missing,
            },
        ) => {
            attribute(
                fields,
                "minecraft:attack_damage",
                if resident.age < 0 { 1.0 } else { 2.0 },
            )?;
            fields.extend([
                ("Brain".into(), brain(jump, Some(ram))),
                ("IsScreamingGoat".into(), Tag::Byte(i8::from(screaming))),
                (
                    "HasLeftHorn".into(),
                    Tag::Byte(i8::from(missing != Some(Horn::Left))),
                ),
                (
                    "HasRightHorn".into(),
                    Tag::Byte(i8::from(missing != Some(Horn::Right))),
                ),
            ]);
        }
        (Creature::Mooshroom, Appearance::Plain) => {
            fields.insert("Type".into(), Tag::String("red".into()));
        }
        (Creature::Panda, Appearance::Panda { main, hidden }) => {
            if main == Gene::Lazy {
                attribute(fields, "minecraft:movement_speed", f64::from(0.07_f32))?;
            } else if main == Gene::Weak && hidden == Gene::Weak {
                attribute(fields, "minecraft:max_health", 10.0)?;
            }
            fields.insert("MainGene".into(), Tag::String(main.name().into()));
            fields.insert("HiddenGene".into(), Tag::String(hidden.name().into()));
        }
        (
            Creature::Parrot,
            Appearance::Parrot {
                variant: variant @ 0..=4,
            },
        ) => {
            fields.insert("Variant".into(), Tag::Int(variant));
            fields.insert("Sitting".into(), Tag::Byte(0));
        }
        (Creature::Turtle, Appearance::Plain) => {
            fields.insert("has_egg".into(), Tag::Byte(0));
            fields.insert(
                "home_pos".into(),
                Tag::IntArray(resident.request.candidate.rule_block.into()),
            );
        }
        _ => return Err(Error::Mob("creature appearance")),
    }
    Ok(())
}

fn brain(jump: i32, ram: Option<i32>) -> Tag {
    let memory = |value| Tag::Compound(Compound::from([("value".into(), Tag::Int(value))]));
    let mut memories = Compound::from([("minecraft:long_jump_cooling_down".into(), memory(jump))]);
    if let Some(ticks) = ram {
        memories.insert("minecraft:ram_cooldown_ticks".into(), memory(ticks));
    }
    Tag::Compound(Compound::from([(
        "memories".into(),
        Tag::Compound(memories),
    )]))
}

fn equine(kind: Creature, appearance: Appearance, fields: &mut Compound) -> Result<(), Error> {
    fields.extend([
        ("Bred".into(), Tag::Byte(0)),
        ("EatingHaystack".into(), Tag::Byte(0)),
        ("Tame".into(), Tag::Byte(i8::from(kind == Creature::Camel))),
        ("Temper".into(), Tag::Int(0)),
    ]);
    if matches!(kind, Creature::Donkey | Creature::Llama) {
        fields.insert("ChestedHorse".into(), Tag::Byte(0));
    }
    match (kind, appearance) {
        (Creature::Camel, Appearance::Plain) => {
            fields.insert("LastPoseTick".into(), Tag::Long(0));
        }
        (Creature::Donkey, Appearance::Donkey { health }) => {
            attribute(fields, "minecraft:max_health", f64::from(health))?;
        }
        (
            Creature::Llama,
            Appearance::Llama {
                variant: variant @ 0..=3,
                strength: strength @ 1..=5,
                health,
            },
        ) => {
            attribute(fields, "minecraft:max_health", f64::from(health))?;
            fields.insert("Variant".into(), Tag::Int(variant));
            fields.insert("Strength".into(), Tag::Int(strength));
        }
        (Creature::Horse, Appearance::Horse(horse)) => {
            if !(0..=4).contains(&(horse.variant >> 8))
                || horse.variant & 255 > 6
                || !(0.11..0.34).contains(&horse.speed)
                || !(0.4..1.01).contains(&horse.jump)
            {
                return Err(Error::Mob("horse attributes"));
            }
            fields.insert("Variant".into(), Tag::Int(horse.variant));
            attribute(fields, "minecraft:max_health", f64::from(horse.health))?;
            attribute(fields, "minecraft:movement_speed", horse.speed)?;
            attribute(fields, "minecraft:jump_strength", horse.jump)?;
        }
        _ => return Err(Error::Mob("equine appearance")),
    }
    Ok(())
}
