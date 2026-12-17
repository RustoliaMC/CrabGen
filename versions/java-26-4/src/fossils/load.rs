//! Validate the stock fossil and overlay processor contracts once per registry.

use super::{COAL, DIAMONDS, Error, Fossils, Pair, Prepared, decoration};
use crate::heightmaps;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::Value;

const ROT: &str = "minecraft:fossil_rot";

impl Fossils {
    /// Load both configured features and their paired bone and ore templates.
    ///
    /// # Errors
    ///
    /// Rejects unknown processors, invalid resources and inconsistent palettes.
    pub fn overworld(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let coal = feature(data, COAL)?;
        let diamonds = feature(data, DIAMONDS)?;
        for key in ["fossil_structures", "overlay_structures"] {
            if coal[key] != diamonds[key] {
                return Err(Error::Field("fossil template lists"));
            }
        }
        let bones = names(&coal["fossil_structures"])?;
        let ores = names(&coal["overlay_structures"])?;
        let mut ids = Vec::with_capacity(16);
        for (bone, ore) in bones.into_iter().zip(ores) {
            ids.extend([bone, ore]);
        }
        for id in [ROT, COAL, DIAMONDS] {
            let list = data
                .worldgen("processor_list", id)
                .map_err(decoration::Error::from)?;
            processors(&list, id)?;
        }
        let state = |name: &str| {
            blocks
                .default_state(name)
                .ok_or(Error::Field("fossil block"))
        };
        let diamond = state("deepslate_diamond_ore")?;
        let protected = heightmaps::tag(data, blocks, "features_cannot_replace")
            .map_err(decoration::Error::from)?
            .into_iter()
            .map(|name| state(&name))
            .collect::<Result<_, _>>()?;
        let mut templates = Prepared::load_many(data, blocks, &ids)?.into_iter();
        let mut pairs = Vec::with_capacity(8);
        while let Some(bone) = templates.next() {
            let mut ore = templates.next().ok_or(Error::Field("fossil pair"))?;
            check(&bone, blocks, "minecraft:bone_block")?;
            check(&ore, blocks, "minecraft:coal_ore")?;
            if bone.size() != ore.size() {
                return Err(Error::Field("fossil size"));
            }
            ore.bind(blocks, diamond)?;
            pairs.push(Pair { bone, ore });
        }
        Ok(Self {
            pairs,
            protected,
            diamond,
            liquids: [state("water")?, state("lava")?],
        })
    }
}

fn feature(data: &DataPack, id: &str) -> Result<Value, Error> {
    let feature = data
        .worldgen("feature", id)
        .map_err(decoration::Error::from)?;
    if feature["type"] != "minecraft:fossil"
        || feature["fossil_processors"] != ROT
        || feature["overlay_processors"] != id
        || feature["max_empty_corners_allowed"] != 4
    {
        return Err(Error::Field("fossil feature"));
    }
    Ok(feature)
}

fn names(value: &Value) -> Result<Vec<&str>, Error> {
    value
        .as_array()
        .filter(|list| list.len() == 8)
        .ok_or(Error::Field("fossil list"))?
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|s| s.starts_with("minecraft:fossil/"))
                .ok_or(Error::Field("fossil id"))
        })
        .collect()
}

fn check(template: &Prepared, blocks: &BlockRegistry, name: &str) -> Result<(), Error> {
    let raw = template.template();
    if !raw.size().iter().all(|n| (1..=16).contains(n))
        || raw.palettes().len() != 1
        || !raw.entities().is_empty()
        || raw.blocks().is_empty()
        || raw.blocks().iter().any(|item| item.nbt.is_some())
        || raw
            .palettes()
            .iter()
            .flatten()
            .any(|&state| blocks.state(state).is_none_or(|s| s.name() != name))
    {
        return Err(Error::Field("fossil template"));
    }
    Ok(())
}

fn processors(list: &Value, id: &str) -> Result<(), Error> {
    let error = || Error::Processor(id.to_owned());
    let items = list["processors"].as_array().ok_or_else(error)?;
    let (rot, protection) = match items.as_slice() {
        [rot, guard] if id != DIAMONDS => (rot, guard),
        [rot, rule, guard] if id == DIAMONDS && diamond_rule(rule) => (rot, guard),
        _ => return Err(error()),
    };
    let integrity = if id == ROT { 0.9 } else { 0.1 };
    if rot["processor_type"] != "minecraft:block_rot"
        || rot["integrity"] != integrity
        || rot.get("rottable_blocks").is_some()
        || protection["processor_type"] != "minecraft:protected_blocks"
        || protection["value"] != "#minecraft:features_cannot_replace"
    {
        return Err(error());
    }
    Ok(())
}

fn diamond_rule(data: &Value) -> bool {
    let Some([rule]) = data["rules"].as_array().map(Vec::as_slice) else {
        return false;
    };
    data["processor_type"] == "minecraft:rule"
        && rule["input_predicate"]["predicate_type"] == "minecraft:block_match"
        && rule["input_predicate"]["block"] == "minecraft:coal_ore"
        && rule["location_predicate"]["predicate_type"] == "minecraft:always_true"
        && rule["output_state"] == "minecraft:deepslate_diamond_ore"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diamonds_require_the_rule_before_the_protected_block_test() {
        let list = serde_json::json!({"processors":[
            {"processor_type":"minecraft:block_rot","integrity":0.1},
            {"processor_type":"minecraft:protected_blocks","value":"#minecraft:features_cannot_replace"}
        ]});
        assert!(processors(&list, COAL).is_ok());
        assert!(processors(&list, DIAMONDS).is_err());
        assert!(processors(&list, ROT).is_err());
    }
}
