//! Resolve stock state tags and biome climate settings outside the hot loop.

use super::{Climate, Error, Freeze, State, Temperature};
use crate::{heightmaps::tag, spawn::full_top};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use std::collections::BTreeMap;

impl Freeze {
    /// Compile the top-layer rules from the verified cache and its registry.
    ///
    /// # Errors
    ///
    /// Rejects incomplete tags, block states or biome climate settings.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            temperature: Temperature::new()?,
            climates: climates(data)?,
            states: states(data, blocks)?,
            water: blocks.state_id("water", [("level", "0")])?,
            ice: blocks.state_id("ice", std::iter::empty::<(&str, &str)>())?,
            snow: blocks.state_id("snow", [("layers", "1")])?,
        })
    }
}

fn climates(data: &DataPack) -> Result<BTreeMap<String, Climate>, Error> {
    let mut result = BTreeMap::new();
    for path in data.paths() {
        let Some(id) = path
            .strip_prefix("data/minecraft/worldgen/biome/")
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        let name = format!("minecraft:{id}");
        let value = data.json(path)?;
        let invalid = || Error::Climate(name.clone());
        let base: f32 =
            serde_json::from_value(value["temperature"].clone()).map_err(|_| invalid())?;
        if !base.is_finite() {
            return Err(invalid());
        }
        let frozen = match value.get("temperature_modifier") {
            None => false,
            Some(v) if v == "frozen" => true,
            Some(_) => return Err(invalid()),
        };
        let precipitation = value["has_precipitation"].as_bool().ok_or_else(invalid)?;
        result.insert(
            name,
            Climate {
                base,
                frozen,
                precipitation,
            },
        );
    }
    Ok(result)
}

fn states(data: &DataPack, blocks: &BlockRegistry) -> Result<Box<[State]>, Error> {
    let air = tag(data, blocks, "air")?;
    let motion = tag(data, blocks, "blocks_motion_in_heightmap")?;
    let denied = tag(data, blocks, "cannot_support_snow_layer")?;
    let allowed = tag(data, blocks, "support_override_snow_layer")?;
    let mut result = Vec::with_capacity(blocks.state_count());
    for n in (0..=u16::MAX).take(blocks.state_count()) {
        let state = blocks
            .state(StateId::new(n))
            .ok_or(crabgen_data::blocks::Error::InvalidReport)?;
        let name = state.name();
        let snow = name == "minecraft:snow";
        let packed = snow && state.properties().any(|p| p == ("layers", "8"));
        let supports_snow = !denied.contains(name)
            && (allowed.contains(name) || packed || full_top(state, motion.contains(name)));
        let snowy = if state.properties().any(|(key, _)| key == "snowy") {
            let props = state
                .properties()
                .map(|(k, v)| (k, if k == "snowy" { "true" } else { v }));
            Some(blocks.state_id(name, props)?)
        } else {
            None
        };
        result.push(State {
            replaceable: air.contains(name) || snow,
            supports_snow,
            snowy,
        });
    }
    Ok(result.into_boxed_slice())
}
