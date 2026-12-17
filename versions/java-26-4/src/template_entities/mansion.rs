//! Extra template payloads required by woodland mansions.

use super::{Compound, Error, Tag, TagType, container, metadata};

pub(super) fn id(name: &str) -> Option<&'static str> {
    match name {
        "minecraft:trapped_chest" => Some("minecraft:trapped_chest"),
        "minecraft:spawner" => Some("minecraft:mob_spawner"),
        "minecraft:gray_wall_banner"
        | "minecraft:black_wall_banner"
        | "minecraft:light_gray_wall_banner" => Some("minecraft:banner"),
        _ => None,
    }
}

pub(super) fn block(at: [i32; 3], id: &str, nbt: Option<Compound>) -> Result<Compound, Error> {
    let mut out = metadata(at, id);
    let Some(mut input) = nbt else {
        match id {
            "minecraft:trapped_chest" => {
                out.insert("Items".into(), Tag::List(TagType::End, vec![]));
            }
            "minecraft:mob_spawner" => {
                for (key, value) in TIMERS {
                    out.insert(key.into(), Tag::Short(value));
                }
                out.insert("SpawnPotentials".into(), Tag::List(TagType::End, vec![]));
            }
            _ => (),
        }
        return Ok(out);
    };
    if input.remove("id").as_ref().and_then(Tag::as_str) != Some(id) {
        return Err(Error::Field("id"));
    }
    match id {
        "minecraft:trapped_chest" => container(id, &mut input, &mut out)?,
        "minecraft:mob_spawner" => spawner(&mut input, &mut out)?,
        "minecraft:banner" => {
            let patterns = input.remove("patterns").ok_or(Error::Field("patterns"))?;
            match patterns.as_list() {
                Some([]) => (),
                Some([Tag::Compound(pattern)])
                    if pattern.len() == 2
                        && ["pattern", "color"]
                            .iter()
                            .all(|&key| pattern.get(key).and_then(Tag::as_str).is_some()) =>
                {
                    out.insert("patterns".into(), patterns);
                }
                _ => return Err(Error::Field("patterns")),
            }
        }
        _ => return Err(Error::Field("id")),
    }
    if !input.is_empty() {
        return Err(Error::Field("mansion block payload"));
    }
    Ok(out)
}

const TIMERS: [(&str, i16); 7] = [
    ("Delay", 20),
    ("MinSpawnDelay", 200),
    ("MaxSpawnDelay", 800),
    ("SpawnCount", 4),
    ("MaxNearbyEntities", 6),
    ("RequiredPlayerRange", 16),
    ("SpawnRange", 4),
];

fn spawner(input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    for (key, _) in TIMERS {
        let Some(value @ Tag::Short(_)) = input.remove(key) else {
            return Err(Error::Field(key));
        };
        out.insert(key.into(), value);
    }
    let data = input.remove("SpawnData").ok_or(Error::Field("SpawnData"))?;
    let entries = input
        .remove("SpawnPotentials")
        .ok_or(Error::Field("SpawnPotentials"))?;
    let Some([Tag::Compound(potential)]) = entries.as_list() else {
        return Err(Error::Field("SpawnPotentials"));
    };
    if potential.get("weight").and_then(Tag::as_int) != Some(1)
        || potential.get("data") != Some(&data)
        || data
            .as_compound()
            .and_then(|c| c.get("entity"))
            .and_then(Tag::as_compound)
            .and_then(|entity| entity.get("id"))
            .and_then(Tag::as_str)
            != Some("minecraft:spider")
    {
        return Err(Error::Field("mansion spawner"));
    }
    out.insert("SpawnData".into(), data);
    out.insert("SpawnPotentials".into(), entries);
    Ok(())
}
