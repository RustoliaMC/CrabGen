//! Trial chamber block entity payloads, before the first simulation tick.

use super::{Compound, Error, Tag};

const DEFAULT_REWARD: &str = "minecraft:chests/trial_chambers/reward";

/// Save fresh vaults with empty runtime state. Vanilla omits its default
/// reward table in the serialized config. It retains both key item variants.
pub(super) fn vault(input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    let Some(Tag::Compound(mut config)) = input.remove("config") else {
        return Err(Error::Field("config"));
    };
    let key = config
        .get("key_item")
        .and_then(Tag::as_compound)
        .ok_or(Error::Field("key_item"))?;
    if key.get("count").and_then(Tag::as_int) != Some(1)
        || !matches!(
            key.get("id").and_then(Tag::as_str),
            Some("minecraft:trial_key" | "minecraft:ominous_trial_key")
        )
    {
        return Err(Error::Field("key_item"));
    }
    match config.get("loot_table").and_then(Tag::as_str) {
        Some(DEFAULT_REWARD) => {
            config.remove("loot_table");
        }
        Some("minecraft:chests/trial_chambers/reward_ominous") => (),
        _ => return Err(Error::Field("loot_table")),
    }
    out.insert("config".into(), Tag::Compound(config));
    out.insert("server_data".into(), Tag::Compound(Compound::new()));
    out.insert("shared_data".into(), Tag::Compound(Compound::new()));
    Ok(())
}

pub(super) fn spawner(input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    let Some(Tag::String(normal)) = input.remove("normal_config") else {
        return Err(Error::Field("normal_config"));
    };
    let Some(Tag::String(ominous)) = input.remove("ominous_config") else {
        return Err(Error::Field("ominous_config"));
    };
    let family = normal
        .strip_suffix("/normal")
        .ok_or(Error::Field("normal_config"))?;
    if !family.starts_with("minecraft:trial_chamber/")
        || ominous.strip_suffix("/ominous") != Some(family)
    {
        return Err(Error::Field("ominous_config"));
    }
    out.insert("normal_config".into(), Tag::String(normal));
    out.insert("ominous_config".into(), Tag::String(ominous));
    Ok(())
}

pub(super) fn pot(input: &mut Compound, out: &mut Compound) -> Result<(), Error> {
    let Some(Tag::Compound(sherds)) = input.remove("sherds") else {
        return Err(Error::Field("sherds"));
    };
    for side in ["front", "back", "left", "right"] {
        if sherds
            .get(side)
            .and_then(Tag::as_compound)
            .and_then(|v| v.get("id"))
            .and_then(Tag::as_str)
            .is_none()
        {
            return Err(Error::Field("sherds"));
        }
    }
    out.insert("sherds".into(), Tag::Compound(sherds));
    if !out.contains_key("LootTable") {
        let Some(item @ Tag::Compound(_)) = input.remove("item") else {
            return Err(Error::Field("item"));
        };
        out.insert("item".into(), item);
    }
    Ok(())
}
