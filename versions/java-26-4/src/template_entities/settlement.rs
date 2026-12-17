//! Block entity defaults and payloads in stock village and camp templates.

use super::{Compound, Error, Tag, TagType, counter, empty_chest, items, metadata, sign};

pub(super) fn id(name: &str) -> Option<&str> {
    Some(match name {
        "minecraft:chest"
        | "minecraft:barrel"
        | "minecraft:campfire"
        | "minecraft:smoker"
        | "minecraft:blast_furnace"
        | "minecraft:furnace"
        | "minecraft:brewing_stand"
        | "minecraft:bell"
        | "minecraft:lectern"
        | "minecraft:creaking_heart" => name,
        "minecraft:oxidized_copper_chest" => "minecraft:chest",
        "minecraft:oxidized_copper_golem_statue" => "minecraft:copper_golem_statue",
        "minecraft:brown_wall_banner" => "minecraft:banner",
        "minecraft:oak_wall_sign" | "minecraft:spruce_wall_sign" => "minecraft:sign",
        _ => return None,
    })
}

const TIMERS: [&str; 4] = [
    "lit_time_remaining",
    "lit_total_time",
    "cooking_time_spent",
    "cooking_total_time",
];

pub(super) fn fresh(at: [i32; 3], name: &str) -> Option<Compound> {
    let id = id(name)?;
    let mut out = metadata(at, id);
    match id {
        "minecraft:chest" => return Some(empty_chest(at)),
        "minecraft:barrel" => {
            out.insert("Items".into(), Tag::List(TagType::End, vec![]));
        }
        "minecraft:campfire" => {
            out.insert("Items".into(), Tag::List(TagType::End, vec![]));
            for key in ["CookingTimes", "CookingTotalTimes"] {
                out.insert(key.into(), Tag::IntArray(vec![0; 4]));
            }
        }
        "minecraft:furnace" | "minecraft:smoker" | "minecraft:blast_furnace" => {
            machine(&mut out, TIMERS);
            out.insert("RecipesUsed".into(), Tag::Compound(Compound::new()));
        }
        "minecraft:brewing_stand" => machine(
            &mut out,
            ["BrewTime", "Fuel", "total_brew_time", "total_fuel"],
        ),
        "minecraft:sign" => {
            out.insert("is_waxed".into(), Tag::Byte(0));
            for key in ["front_text", "back_text"] {
                out.insert(
                    key.into(),
                    Tag::Compound(Compound::from([
                        ("has_glowing_text".into(), Tag::Byte(0)),
                        ("color".into(), Tag::String("black".into())),
                        (
                            "messages".into(),
                            Tag::List(TagType::String, vec![Tag::String(String::new()); 4]),
                        ),
                    ])),
                );
            }
        }
        _ => (),
    }
    Some(out)
}

fn machine(out: &mut Compound, keys: [&str; 4]) {
    out.extend(keys.map(|key| (key.to_owned(), Tag::Int(0))));
    out.insert("Items".into(), Tag::List(TagType::End, vec![]));
    out.insert("speed_multiplier".into(), Tag::Float(1.0));
}

pub(super) fn assign(id: &str, input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    match id {
        "minecraft:furnace" | "minecraft:smoker" | "minecraft:blast_furnace" => {
            for key in TIMERS {
                out.insert(key.into(), counter(input, key)?);
            }
            let Some(recipes @ Tag::Compound(_)) = input.remove("RecipesUsed") else {
                return Err(Error::Field("RecipesUsed"));
            };
            out.insert("RecipesUsed".into(), recipes);
            out.insert("Items".into(), items(input)?);
            out.insert("speed_multiplier".into(), Tag::Float(1.0));
        }
        "minecraft:brewing_stand" => {
            for key in ["BrewTime", "Fuel"] {
                out.insert(key.into(), counter(input, key)?);
            }
            out.insert("Items".into(), items(input)?);
            out.insert("total_brew_time".into(), Tag::Int(400));
            out.insert("total_fuel".into(), Tag::Int(20));
            out.insert("speed_multiplier".into(), Tag::Float(1.0));
        }
        "minecraft:sign" => sign(input, out)?,
        "minecraft:campfire" => {
            out.insert("Items".into(), items(input)?);
            for key in ["CookingTimes", "CookingTotalTimes"] {
                let Some(Tag::IntArray(times)) = input.remove(key) else {
                    return Err(Error::Field(key));
                };
                if times.len() != 4 {
                    return Err(Error::Field(key));
                }
                out.insert(key.into(), Tag::IntArray(times));
            }
        }
        "minecraft:banner" => {
            if !input
                .remove("patterns")
                .is_some_and(|patterns| patterns.as_list() == Some(&[]))
            {
                return Err(Error::Field("patterns"));
            }
        }
        "minecraft:bell"
        | "minecraft:lectern"
        | "minecraft:copper_golem_statue"
        | "minecraft:creaking_heart" => (),
        _ => return Err(Error::Field("id")),
    }
    if let Some(components) = input.remove("components")
        && !components.as_compound().is_some_and(Compound::is_empty)
    {
        return Err(Error::Field("components"));
    }
    if !input.is_empty() {
        return Err(Error::Field("unexpected settlement block payload"));
    }
    Ok(())
}
