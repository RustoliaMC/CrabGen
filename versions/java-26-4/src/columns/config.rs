//! Parse the normal Overworld's three column predicates and layer layouts.

use super::{Allowed, BlockRegistry, Column, DataPack, Error, Height, Layer, Provider};
use serde_json::Value;

fn air(raw: &Value) -> bool {
    raw["type"] == "minecraft:matching_block_tag"
        && raw["tag"] == "minecraft:air"
        && raw.get("offset").is_none()
}

fn water(raw: &Value, dy: i64) -> bool {
    if raw["type"] != "minecraft:matching_blocks" || raw["blocks"] != "minecraft:water" {
        return false;
    }
    match raw.get("offset") {
        None => dy == 0,
        Some(offset) => offset
            .as_array()
            .is_some_and(|v| v.as_slice() == [0, dy, 0]),
    }
}

impl Allowed {
    fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        if air(raw) {
            return Ok(Self::Air);
        }
        let Some([first, second]) = raw["predicates"].as_array().map(Vec::as_slice) else {
            return Err(Error::Field("column predicates"));
        };
        if raw.get("offset").is_some() {
            return Err(Error::Field("predicate offset"));
        }
        let source = blocks
            .default_state("water")
            .ok_or(Error::Field("water state"))?;
        match raw["type"].as_str() {
            Some("minecraft:any_of") if air(first) && water(second, 0) => {
                Ok(Self::AirOrWater(source))
            }
            Some("minecraft:all_of") if water(first, 0) && water(second, 1) => {
                Ok(Self::WaterPair(source))
            }
            _ => Err(Error::Field("column placement test")),
        }
    }
}

impl Column {
    pub(super) fn parse(
        data: &DataPack,
        blocks: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        let allowed = Allowed::parse(blocks, &raw["allowed_placement"])?;
        let step = match raw["direction"].as_str() {
            Some("up") => 1,
            Some("down") => -1,
            _ => return Err(Error::Field("direction")),
        };
        let tip = raw["prioritize_tip"]
            .as_bool()
            .ok_or(Error::Field("prioritize_tip"))?;
        let layers = raw["layers"]
            .as_array()
            .filter(|v| (1..=2).contains(&v.len()))
            .ok_or(Error::Field("layers"))?
            .iter()
            .map(|layer| {
                Ok(Layer {
                    height: Height::parse(&layer["height"])?,
                    provider: Provider::parse(data, blocks, &layer["provider"])?,
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Self {
            layers,
            step,
            allowed,
            tip,
        })
    }
}
