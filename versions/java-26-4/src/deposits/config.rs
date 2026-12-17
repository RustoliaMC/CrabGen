//! Resolve only the normal Overworld's disk and spring definitions.

use super::{Deposits, Disk, Error, Feature, Fluid, Provider, Spring, StateId, states};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::Value;
use std::collections::BTreeMap;

fn block(registry: &BlockRegistry, name: &str) -> Result<StateId, Error> {
    registry
        .default_state(name)
        .ok_or_else(|| crabgen_data::blocks::Error::UnknownBlock(name.to_owned()).into())
}

fn targets(registry: &BlockRegistry, raw: &Value) -> Result<Vec<StateId>, Error> {
    raw.as_array()
        .filter(|list| (1..=16).contains(&list.len()))
        .ok_or(Error::Field("block list"))?
        .iter()
        .map(|v| block(registry, v.as_str().ok_or(Error::Field("block name"))?))
        .collect()
}

fn state(registry: &BlockRegistry, raw: &Value) -> Result<StateId, Error> {
    let name = raw["id"].as_str().ok_or(Error::Field("state id"))?;
    let Some(properties) = raw.get("properties") else {
        return block(registry, name);
    };
    let entries = properties
        .as_object()
        .ok_or(Error::Field("properties"))?
        .iter()
        .map(|(key, value)| Ok((key, value.as_str().ok_or(Error::Field("property value"))?)))
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(registry.state_id(name, entries)?)
}

fn bounded(raw: &Value, max: i32) -> Result<i32, Error> {
    raw.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (0..=max).contains(n))
        .ok_or(Error::Field("disk dimension"))
}

fn offset(raw: &Value, y: i64) -> bool {
    let Some([x, h, z]) = raw["offset"].as_array().map(Vec::as_slice) else {
        return false;
    };
    *x == 0 && *h == y && *z == 0
}

impl Provider {
    fn parse(blocks: &BlockRegistry, value: &Value) -> Result<Self, Error> {
        if value.get("type").is_none() {
            return Ok(Self::Constant(state(blocks, value)?));
        }
        if value["type"] != "minecraft:rule_based" {
            return Err(Error::Field("provider type"));
        }
        let Some([rule]) = value["rules"].as_array().map(Vec::as_slice) else {
            return Err(Error::Field("disk rule count"));
        };
        let then = state(blocks, &rule["then"])?;
        let fallback = state(blocks, &value["fallback"])?;
        let test = &rule["if_true"];
        match test["type"].as_str() {
            Some("minecraft:matching_blocks")
                if test["blocks"] == "minecraft:air" && offset(test, -1) =>
            {
                Ok(Self::Support {
                    air: block(blocks, "air")?,
                    stable: then,
                    falling: fallback,
                })
            }
            Some("minecraft:not") if test["predicate"]["type"] == "minecraft:any_of" => {
                let Some([solid, fluid]) = test["predicate"]["predicates"]
                    .as_array()
                    .map(Vec::as_slice)
                else {
                    return Err(Error::Field("disk surface checks"));
                };
                if solid["type"] != "minecraft:solid"
                    || !offset(solid, 1)
                    || fluid["type"] != "minecraft:matching_fluids"
                    || !offset(fluid, 1)
                    || fluid["fluids"] != "minecraft:water"
                    || fluid["state"]["source"] != "true"
                {
                    return Err(Error::Field("disk surface predicate"));
                }
                Ok(Self::Surface {
                    covered: fallback,
                    open: then,
                })
            }
            _ => Err(Error::Field("disk rule")),
        }
    }
}

impl Disk {
    fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let radius = &raw["radius"];
        let min = bounded(&radius["min_inclusive"], 6)?;
        let max = bounded(&radius["max_inclusive"], 6)?;
        if min > max
            || radius["type"] != "minecraft:uniform"
            || raw["target"]["type"] != "minecraft:matching_blocks"
        {
            return Err(Error::Field("disk radius or target"));
        }
        Ok(Self {
            radius: [min, max],
            half_height: bounded(&raw["half_height"], 2)?,
            targets: targets(blocks, &raw["target"]["blocks"])?,
            provider: Provider::parse(blocks, &raw["state_provider"])?,
        })
    }
}

impl Spring {
    fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        // All three normal Overworld springs use these stock codec defaults.
        let source = &raw["state"];
        if raw.get("requires_block_below").is_some_and(|v| v != true)
            || raw.get("rock_count").is_some_and(|v| v != 4)
            || raw.get("hole_count").is_some_and(|v| v != 1)
            || source["properties"]["source"] != "true"
            || source["properties"]["level"] != "8"
        {
            return Err(Error::Field("spring settings"));
        }
        let name = source["id"].as_str().ok_or(Error::Field("spring fluid"))?;
        let fluid = match name {
            "minecraft:water" => Fluid::Water,
            "minecraft:lava" => Fluid::Lava,
            _ => return Err(Error::Field("spring fluid type")),
        };
        Ok(Self {
            fluid,
            block: blocks.state_id(name, [("level", "0")])?,
            valid: targets(blocks, &raw["valid_blocks"])?,
        })
    }
}

impl Deposits {
    /// Compile the five disks and three springs in the pinned normal Overworld.
    /// Supply the block registry from the same verified cache.
    ///
    /// # Errors
    ///
    /// Fails if a definition, tag, state or rule is missing or unsupported.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut features = BTreeMap::new();
        for id in [
            "disk_clay",
            "disk_grass",
            "disk_gravel",
            "disk_sand",
            "ice_patch",
            "spring_lava_overworld",
            "spring_lava_frozen",
            "spring_water",
        ] {
            let key = format!("minecraft:{id}");
            let raw = data.worldgen("feature", &key)?;
            let feature = match raw["type"].as_str() {
                Some("minecraft:disk") => Feature::Disk(Disk::parse(blocks, &raw)?),
                Some("minecraft:spring_feature") => Feature::Spring(Spring::parse(blocks, &raw)?),
                _ => return Err(Error::Field("feature type")),
            };
            features.insert(key, feature);
        }
        Ok(Self {
            features,
            states: states::States::load(data, blocks)?,
            void_air: block(blocks, "void_air")?,
        })
    }
}
