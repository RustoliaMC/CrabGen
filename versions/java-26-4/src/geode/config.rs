//! Bind the stock amethyst feature and all oriented bud variants.

use super::{
    DIRECTIONS, Error, Fluid, Geode, Materials, NormalNoise, State, StateId, WorldgenRandom,
};
use crate::heightmaps::{self, Kind, tag};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, BlockState},
};
use crabgen_worldgen::random::LegacyRandom;
use serde_json::Value;

impl Geode {
    /// Resolve the normal Overworld geode from the verified 26.4 cache.
    /// Supply the world seed, independently of the current feature seed.
    ///
    /// # Errors
    ///
    /// Rejects unsupported providers, invalid tags, missing block states
    /// and noise initialization failures.
    pub fn load(data: &DataPack, blocks: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        let spec = data.worldgen("feature", "minecraft:amethyst_geode")?;
        if spec["type"] != "minecraft:geode"
            || !spec["layers"]
                .as_object()
                .is_some_and(serde_json::Map::is_empty)
        {
            return Err(Error::Field("layers"));
        }
        let wall = &spec["outer_wall_distance"];
        if wall["type"] != "minecraft:uniform" {
            return Err(Error::Field("outer_wall_distance"));
        }
        let min = integer(wall, "min_inclusive", 1, 20)?;
        let max = integer(wall, "max_inclusive", min, 20)?;
        let settings = &spec["blocks"];
        let mut random = WorldgenRandom::new(LegacyRandom::new(seed));
        Ok(Self {
            noise: NormalNoise::parity(&mut random, -4, &[1.0])?,
            states: states(data, blocks, settings)?,
            materials: Materials::load(blocks, settings)?,
            void_air: blocks
                .default_state("void_air")
                .ok_or(Error::Field("void_air"))?,
            invalid_limit: integer(&spec, "invalid_blocks_threshold", 0, 4)?,
            wall: [min, max],
            crack_chance: chance(&spec["crack"], "generate_crack_chance")?,
            alternate_chance: chance(&spec, "use_alternate_layer0_chance")?,
        })
    }
}

fn integer(spec: &Value, key: &'static str, min: i32, max: i32) -> Result<i32, Error> {
    spec[key]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .filter(|v| (min..=max).contains(v))
        .ok_or(Error::Field(key))
}

fn chance(spec: &Value, key: &'static str) -> Result<f64, Error> {
    spec[key]
        .as_f64()
        .filter(|p| (0.0..=1.0).contains(p))
        .ok_or(Error::Field(key))
}

impl Materials {
    fn load(blocks: &BlockRegistry, spec: &Value) -> Result<Self, Error> {
        let material = |field: &'static str| {
            spec[field]["id"]
                .as_str()
                .and_then(|name| blocks.default_state(name))
                .ok_or(Error::Field(field))
        };
        let filling = material("filling_provider")?;
        if Some(filling) != blocks.default_state("air") {
            return Err(Error::Field("filling_provider"));
        }
        let kinds = spec["inner_placements"]
            .as_array()
            .filter(|v| v.len() == 4)
            .ok_or(Error::Field("inner_placements"))?;
        let mut placements = [[[filling; 2]; 6]; 4];
        for (entry, oriented) in kinds.iter().zip(&mut placements) {
            let name = entry.as_str().ok_or(Error::Field("inner_placements"))?;
            for ((direction, _), pair) in DIRECTIONS.into_iter().zip(oriented) {
                for (wet, out) in ["false", "true"].into_iter().zip(pair) {
                    *out = blocks.state_id(name, [("facing", direction), ("waterlogged", wet)])?;
                }
            }
        }
        Ok(Self {
            filling,
            alternate: material("alternate_inner_layer_provider")?,
            inner: material("inner_layer_provider")?,
            middle: material("middle_layer_provider")?,
            outer: material("outer_layer_provider")?,
            placements,
        })
    }
}

fn states(data: &DataPack, blocks: &BlockRegistry, spec: &Value) -> Result<Box<[State]>, Error> {
    let heights = heightmaps::Rules::load(data, blocks)?;
    let members = |key: &'static str| {
        let id = spec[key]
            .as_str()
            .and_then(|s| s.strip_prefix("#minecraft:"))
            .ok_or(Error::Field(key))?;
        Ok::<_, Error>(tag(data, blocks, id)?)
    };
    let invalid = members("invalid_blocks")?;
    let protected = members("cannot_replace")?;
    let mut entries = Vec::with_capacity(blocks.state_count());
    for number in (0..=u16::MAX).take(blocks.state_count()) {
        let id = StateId::new(number);
        let state = blocks.state(id).ok_or(Error::Field("state"))?;
        let info = heights.predicates(id).ok_or(Error::Field("state"))?;
        let air = !info.matches(Kind::WorldSurface);
        let (fluid, waterlogged) = liquid(state, air, info.has_fluid())?;
        entries.push(State {
            invalid: air || invalid.contains(state.name()),
            protected: protected.contains(state.name()),
            fluid,
            waterlogged,
        });
    }
    Ok(entries.into_boxed_slice())
}

fn liquid(
    state: BlockState<'_>,
    air: bool,
    wet: bool,
) -> Result<(Option<Fluid>, Option<bool>), Error> {
    if !wet {
        return Ok((None, air.then_some(false)));
    }
    let (fluid, growth) = match state.name() {
        "minecraft:lava" => (Fluid::Lava, None),
        "minecraft:water" => {
            let level = state
                .properties()
                .find_map(|(k, v)| (k == "level").then_some(v))
                .and_then(|v| v.parse::<u8>().ok())
                .ok_or(Error::Field("water level"))?;
            (
                Fluid::Water,
                (level == 0 || level >= 8).then_some(level == 0),
            )
        }
        _ => (Fluid::Water, None),
    };
    Ok((Some(fluid), growth))
}
