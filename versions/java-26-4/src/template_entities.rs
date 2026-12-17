//! Stock 26.4 igloo, marine and trial chamber payloads at placement time.

#[cfg(test)]
mod tests;
mod trial;

use crate::spawn_traits::SpawnTraits;
use crabgen_data::blocks::{BlockRegistry, StateId};
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::random::{InvalidBound, RandomSource};

/// Loot table selected by an igloo chest marker.
pub const IGLOO_LOOT: &str = "minecraft:chests/igloo_chest";

/// A malformed effect or an unsupported spawn branch.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Unknown or incompatible block entity state.
    #[error("unsupported template block entity state {0:?}")]
    State(StateId),
    /// Unexpected template content.
    #[error("invalid template block entity field {0}")]
    Field(&'static str),
    /// The drowned needs a separate vehicle with a passenger record.
    #[error("unsupported drowned vehicle {0}")]
    Vehicle(&'static str),
    /// The random source did not accept the equipment bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Materialize a block entity from the oriented state and local NBT of
/// [`crate::template_blocks::Effect::BlockEntity`]. Use `None` to check
/// for the implicit chest produced by an ocean ruin marker. The 26.4 red
/// bed has no block entity. Apply [`loot`] for subsequent chest markers.
///
/// The result contains full metadata except the full-chunk packing flag.
/// Handles stock igloo, shipwreck, cold ruin and trial chamber payloads.
/// Keep the result through property changes and discard it on replacement.
///
/// # Errors
///
/// Rejects unknown states, unsupported payloads and malformed fields.
pub fn block(
    blocks: &BlockRegistry,
    at: [i32; 3],
    state: StateId,
    nbt: Option<Compound>,
) -> Result<Option<Compound>, Error> {
    let name = blocks.state(state).ok_or(Error::State(state))?.name();
    let Some(mut input) = nbt else {
        return Ok((name == "minecraft:chest").then(|| empty_chest(at)));
    };
    let id = match name {
        "minecraft:chest"
        | "minecraft:furnace"
        | "minecraft:brewing_stand"
        | "minecraft:dispenser"
        | "minecraft:barrel"
        | "minecraft:hopper"
        | "minecraft:decorated_pot"
        | "minecraft:trial_spawner"
        | "minecraft:vault" => name,
        "minecraft:suspicious_gravel" => "minecraft:brushable_block",
        "minecraft:oak_wall_sign" => "minecraft:sign",
        _ => return Err(Error::State(state)),
    };
    if let Some(value) = input.remove("id")
        && value.as_str() != Some(id)
    {
        return Err(Error::Field("id"));
    }
    let mut out = metadata(at, id);
    match id {
        "minecraft:chest"
        | "minecraft:brushable_block"
        | "minecraft:barrel"
        | "minecraft:dispenser"
        | "minecraft:hopper"
        | "minecraft:decorated_pot" => {
            container(id, &mut input, &mut out)?;
        }
        "minecraft:vault" => trial::vault(&mut input, &mut out)?,
        "minecraft:trial_spawner" => trial::spawner(&mut input, &mut out)?,
        "minecraft:furnace" => {
            for key in [
                "lit_time_remaining",
                "lit_total_time",
                "cooking_time_spent",
                "cooking_total_time",
            ] {
                out.insert(key.into(), counter(&mut input, key)?);
            }
            let Some(recipes @ Tag::Compound(_)) = input.remove("RecipesUsed") else {
                return Err(Error::Field("RecipesUsed"));
            };
            out.insert("RecipesUsed".into(), recipes);
            out.insert("Items".into(), items(&mut input)?);
            out.insert("speed_multiplier".into(), Tag::Float(1.0));
        }
        "minecraft:brewing_stand" => {
            for key in ["BrewTime", "Fuel"] {
                out.insert(key.into(), counter(&mut input, key)?);
            }
            out.insert("Items".into(), items(&mut input)?);
            out.insert("total_brew_time".into(), Tag::Int(400));
            out.insert("total_fuel".into(), Tag::Int(20));
            out.insert("speed_multiplier".into(), Tag::Float(1.0));
        }
        "minecraft:sign" => sign(&mut input, &mut out)?,
        _ => return Err(Error::State(state)),
    }
    Ok(Some(out))
}

fn container(id: &str, input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    let seed = match input.remove("LootTableSeed") {
        Some(Tag::Long(seed)) => seed,
        Some(_) => return Err(Error::Field("LootTableSeed")),
        None => 0,
    };
    match input.remove("LootTable") {
        Some(Tag::String(table)) if !table.is_empty() => add_loot(out, &table, seed),
        None if id == "minecraft:decorated_pot" => (),
        None if id != "minecraft:brushable_block" => {
            out.insert("Items".into(), items(input)?);
        }
        _ => return Err(Error::Field("LootTable")),
    }
    if id == "minecraft:hopper" {
        let Some(value @ Tag::Int(_)) = input.remove("TransferCooldown") else {
            return Err(Error::Field("TransferCooldown"));
        };
        out.insert("TransferCooldown".into(), value);
    }
    if id == "minecraft:decorated_pot" {
        trial::pot(input, out)?;
    }
    Ok(())
}

fn metadata([x, y, z]: [i32; 3], id: &str) -> Compound {
    Compound::from([
        ("id".into(), Tag::String(id.to_owned())),
        ("components".into(), Tag::Compound(Compound::new())),
        ("x".into(), Tag::Int(x)),
        ("y".into(), Tag::Int(y)),
        ("z".into(), Tag::Int(z)),
    ])
}

fn empty_chest(at: [i32; 3]) -> Compound {
    let mut fields = metadata(at, "minecraft:chest");
    fields.insert("Items".into(), Tag::List(TagType::End, vec![]));
    fields
}

/// Replace the empty stock chest payload after a `Loot` or `IglooChest`
/// marker. The marker assigns a loot seed independent of any earlier
/// template seed. Zero seeds have no saved `LootTableSeed` field.
#[must_use]
pub fn loot(at: [i32; 3], table: &str, loot_seed: i64) -> Compound {
    let mut fields = metadata(at, "minecraft:chest");
    add_loot(&mut fields, table, loot_seed);
    fields
}

fn add_loot(out: &mut Compound, table: &str, seed: i64) {
    out.insert("LootTable".into(), Tag::String(table.into()));
    if seed != 0 {
        out.insert("LootTableSeed".into(), Tag::Long(seed));
    }
}

fn items(input: &mut Compound) -> Result<Tag, Error> {
    match input.remove("Items") {
        Some(Tag::List(_, list)) if list.is_empty() => Ok(Tag::List(TagType::End, vec![])),
        Some(items @ Tag::List(TagType::Compound, _)) => Ok(items),
        _ => Err(Error::Field("Items")),
    }
}

fn counter(input: &mut Compound, key: &'static str) -> Result<Tag, Error> {
    let value = match input.remove(key) {
        Some(Tag::Int(v)) => v,
        Some(Tag::Short(v)) => i32::from(v),
        Some(Tag::Byte(v)) => i32::from(v),
        _ => return Err(Error::Field(key)),
    };
    Ok(Tag::Int(value))
}

fn sign(input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    let Some(flag @ Tag::Byte(_)) = input.remove("allow_op_features") else {
        return Err(Error::Field("allow_op_features"));
    };
    out.insert("allow_op_features".into(), flag);
    out.insert("is_waxed".into(), Tag::Byte(0));
    for key in ["front_text", "back_text"] {
        let Some(Tag::Compound(mut face)) = input.remove(key) else {
            return Err(Error::Field(key));
        };
        let Some(Tag::List(_, messages)) = face.remove("messages") else {
            return Err(Error::Field("messages"));
        };
        if messages.len() != 4
            || face
                .remove("filtered_messages")
                .is_some_and(|filtered| filtered.as_list() != Some(&messages))
        {
            return Err(Error::Field("sign lines"));
        }
        let mut lines = Vec::with_capacity(4);
        for message in messages {
            let Tag::Compound(mut fields) = message else {
                return Err(Error::Field("sign message"));
            };
            let Some(text @ Tag::String(_)) = fields.remove("text") else {
                return Err(Error::Field("sign text"));
            };
            if !fields.is_empty() {
                return Err(Error::Field("styled sign text"));
            }
            lines.push(text);
        }
        face.insert("messages".into(), Tag::List(TagType::String, lines));
        out.insert(key.into(), Tag::Compound(face));
    }
    Ok(())
}

/// Main-hand item rolled at fresh drowned creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weapon {
    /// A fishing rod.
    FishingRod,
    /// A trident.
    Trident,
}

/// Region-dependent part of a drowned spawn in a new normal world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drowned {
    /// Common mob follow-range bonus and hand preference.
    pub traits: SpawnTraits,
    /// Juvenile spawn.
    pub baby: bool,
    /// Equipped main-hand weapon, if any.
    pub weapon: Option<Weapon>,
    /// Whether the off hand holds a guaranteed-drop nautilus shell.
    pub shell: bool,
}

impl Drowned {
    /// Consume the live region stream at a cold ocean ruin marker. Assumes
    /// initial normal difficulty (special multiplier zero), ordinary dates
    /// and no accessible pre-existing chickens during world generation.
    /// Private entity attributes are independent of this region stream.
    ///
    /// # Errors
    ///
    /// Stop the placement on a rejected draw or an unsupported jockey.
    /// After a failure the stream must not be reused.
    pub fn draw(region: &mut impl RandomSource) -> Result<Self, Error> {
        let traits = SpawnTraits::draw(region);
        region.next_float(); // Pick-up chance is zero at this difficulty.
        let baby = region.next_float() < 0.05;
        if baby && f64::from(region.next_float()) >= 0.05 && f64::from(region.next_float()) < 0.05 {
            return Err(Error::Vehicle("minecraft:chicken"));
        }
        region.next_float(); // Door breaking is disabled.
        let weapon = if f64::from(region.next_float()) > 0.9 {
            let item = if region.next_int_bound(16)? < 10 {
                Weapon::Trident
            } else {
                Weapon::FishingRod
            };
            region.next_float(); // Enchantment chance is zero, but only drawn with an item.
            Some(item)
        } else {
            None
        };
        let shell = region.next_float() < 0.03;
        if weapon == Some(Weapon::Trident) && region.next_float() < 0.5 && !baby {
            return Err(Error::Vehicle("minecraft:zombie_nautilus"));
        }
        Ok(Self {
            traits,
            baby,
            weapon,
            shell,
        })
    }
}
