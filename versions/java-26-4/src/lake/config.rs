//! Bind the two lake definitions to the pinned local registry.

use super::{Error, Lake, Materials, StateId, states};
use crate::heightmaps::tag;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::Value;
use std::collections::BTreeSet;

fn excluded(
    data: &DataPack,
    blocks: &BlockRegistry,
    settings: &Value,
    field: &'static str,
) -> Result<BTreeSet<StateId>, Error> {
    let test = &settings[field];
    let predicate = &test["predicate"];
    if test["type"] != "minecraft:not" || predicate["type"] != "minecraft:matching_block_tag" {
        return Err(Error::Field(field));
    }
    let id = predicate["tag"]
        .as_str()
        .and_then(|v| v.strip_prefix("minecraft:"))
        .ok_or(Error::Field(field))?;
    tag(data, blocks, id)?
        .into_iter()
        .map(|name| blocks.default_state(&name).ok_or(Error::Field(field)))
        .collect()
}

impl Lake {
    /// Load both lake definitions and resolve their shared block tags.
    ///
    /// # Errors
    ///
    /// Rejects unsupported feature settings and missing tag or state data.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let spec = data.worldgen("feature", "minecraft:lake_lava")?;
        if spec["type"] != "minecraft:lake" || spec["can_place_feature"]["type"] != "minecraft:true"
        {
            return Err(Error::Field("can_place_feature"));
        }
        if spec["barrier"]["id"] != "minecraft:stone"
            || spec["fluid"]["id"] != "minecraft:lava"
            || spec["fluid"]["properties"]["level"] != "0"
        {
            return Err(Error::Field("lake materials"));
        }
        let pool = data.worldgen("feature", "minecraft:sulfur_pool")?;
        let water = &pool["features"][0]["feature"];
        let test = &water["can_place_feature"];
        if pool["type"] != "minecraft:sequence"
            || water["type"] != "minecraft:lake"
            || water["barrier"]["id"] != "minecraft:sulfur"
            || water["fluid"]["id"] != "minecraft:water"
            || water["fluid"]["properties"]["level"] != "0"
            || test["type"] != "minecraft:not"
            || test["predicate"]["type"] != "minecraft:matching_blocks"
            || test["predicate"]["blocks"] != "minecraft:sulfur_spike"
            || spec["can_replace_with_air_or_fluid"] != water["can_replace_with_air_or_fluid"]
            || spec["can_replace_with_barrier"] != water["can_replace_with_barrier"]
        {
            return Err(Error::Field("sulfur pool"));
        }
        let block = |name| blocks.state_id(name, std::iter::empty::<(&str, &str)>());
        Ok(Self {
            states: states::States::load(data, blocks)?,
            protected: excluded(data, blocks, &spec, "can_replace_with_air_or_fluid")?,
            unlined: excluded(data, blocks, &spec, "can_replace_with_barrier")?,
            lava: Materials {
                fluid: blocks.state_id("lava", [("level", "0")])?,
                barrier: block("stone")?,
                forbidden_wall: None,
            },
            sulfur: Materials {
                fluid: blocks.state_id("water", [("level", "0")])?,
                barrier: block("sulfur")?,
                forbidden_wall: Some(
                    blocks
                        .default_state("sulfur_spike")
                        .ok_or(Error::Field("sulfur spike"))?,
                ),
            },
            cave_air: block("cave_air")?,
            void_air: block("void_air")?,
        })
    }
}
