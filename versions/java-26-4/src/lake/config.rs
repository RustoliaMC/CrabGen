//! Bind the one configured lava feature to the pinned local registry.

use super::{Error, Lake, StateId, states};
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
    /// Load the configured feature and resolve its block tags.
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
        let block = |name| blocks.state_id(name, std::iter::empty::<(&str, &str)>());
        Ok(Self {
            states: states::States::load(data, blocks)?,
            protected: excluded(data, blocks, &spec, "can_replace_with_air_or_fluid")?,
            unlined: excluded(data, blocks, &spec, "can_replace_with_barrier")?,
            lava: blocks.state_id("lava", [("level", "0")])?,
            stone: block("stone")?,
            cave_air: block("cave_air")?,
            void_air: block("void_air")?,
        })
    }
}
