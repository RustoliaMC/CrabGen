//! Resolve the two stock definitions, their primary supports and all
//! possible waterlogged face combinations once per registry.

use super::{
    DOWN, EAST, Error, Kind, LICHEN, Multiface, NORTH, Preset, SOUTH, State, UP, VEIN, WATERLOGGED,
    WEST, sculk, support,
};
use crate::{decoration::states, heightmaps};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, BlockState, StateId},
};
use std::collections::BTreeSet;

const PROPERTIES: [&str; 7] = [
    "down",
    "up",
    "north",
    "south",
    "west",
    "east",
    "waterlogged",
];

fn combinations(blocks: &BlockRegistry, id: &str) -> Result<[StateId; 128], Error> {
    let mut variants = [StateId::new(0); 128];
    for (mask, state) in variants.iter_mut().enumerate() {
        let properties = PROPERTIES.iter().enumerate().map(|(i, &key)| {
            (
                key,
                if mask & (1 << i) == 0 {
                    "false"
                } else {
                    "true"
                },
            )
        });
        *state = blocks.state_id(id, properties)?;
    }
    Ok(variants)
}

fn existing(state: BlockState<'_>) -> u8 {
    let mut mask = 0;
    for (i, key) in PROPERTIES.iter().enumerate() {
        if state.properties().any(|p| p == (*key, "true")) {
            mask |= 1 << i;
        }
    }
    mask
}

impl Preset {
    fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        id: &'static str,
    ) -> Result<(Self, BTreeSet<String>), Error> {
        let feature = data.worldgen("feature", id)?;
        let vein = id == VEIN;
        let chance = if vein { 1.0_f32 } else { 0.5 };
        if feature["type"] != "minecraft:multiface_growth"
            || feature["block"] != id
            || feature["can_place_on_wall"] != true
            || feature["can_place_on_ceiling"] != true
            || feature
                .get("can_place_on_floor")
                .is_some_and(|v| !v.is_boolean())
            || feature["can_place_on_floor"].as_bool().unwrap_or(false) != vein
            || feature["search_range"] != 20
            || feature
                .get("chance_of_spreading")
                .map_or(Some(0.5), serde_json::Value::as_f64)
                != Some(f64::from(chance))
        {
            return Err(Error::Feature(id.to_owned()));
        }
        let mut supports = BTreeSet::new();
        for entry in feature["can_be_placed_on"]
            .as_array()
            .ok_or_else(|| Error::Feature(id.to_owned()))?
        {
            let name = entry
                .as_str()
                .ok_or_else(|| Error::Feature(id.to_owned()))?;
            if blocks.default_state(name).is_none() || !supports.insert(name.to_owned()) {
                return Err(Error::Feature(id.to_owned()));
            }
        }
        if supports.is_empty() {
            return Err(Error::Feature(id.to_owned()));
        }
        // Ceiling first, then floor if enabled, then Plane.HORIZONTAL.
        let preset = Self {
            kind: if vein { Kind::Vein } else { Kind::Lichen },
            directions: if vein {
                &[UP, DOWN, NORTH, EAST, SOUTH, WEST]
            } else {
                &[UP, NORTH, EAST, SOUTH, WEST]
            },
            chance,
            variants: combinations(blocks, id)?,
        };
        Ok((preset, supports))
    }
}

impl Multiface {
    /// Compile growth rules and per-state shape information from the local cache.
    ///
    /// # Errors
    ///
    /// Returns an error for missing or unsupported features, states or tags.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        if data.worldgen("feature", "minecraft:vines")?["type"] != "minecraft:vines" {
            return Err(Error::Feature("minecraft:vines".into()));
        }
        let vine = blocks
            .default_state("vine")
            .ok_or_else(|| Error::Feature("minecraft:vine".into()))?;
        let face = |key| crate::feature_values::replace(blocks, vine, key, "true");
        let (lichen, lichen_on) = Preset::load(data, blocks, LICHEN)?;
        let (vein, vein_on) = Preset::load(data, blocks, VEIN)?;
        let lookup = states::States::load(data, blocks)?;
        let fire = heightmaps::tag(data, blocks, "fire")?;
        let convert = heightmaps::tag(data, blocks, "sculk_replaceable_world_gen")?;
        let prefer = heightmaps::tag(data, blocks, "sculk_replaceable")?;
        let inhibit = heightmaps::tag(data, blocks, "sculk_growth_inhibitors")?;
        let mut states = Vec::with_capacity(blocks.state_count());
        for number in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(number);
            let state = blocks
                .state(id)
                .ok_or(crabgen_data::blocks::Error::InvalidReport)?;
            let info = lookup.get(id)?;
            let name = state.name();
            let kind = match name {
                LICHEN => Kind::Lichen,
                VEIN => Kind::Vein,
                "minecraft:sculk" => Kind::Sculk,
                "minecraft:water" if state.is_default() => Kind::Source,
                "minecraft:water" => Kind::Flowing,
                _ if info.has(states::AIR) => Kind::Air,
                _ => Kind::Other,
            };
            let (attach, sturdy) = support::masks(state, info);
            states.push(State {
                kind,
                mask: if matches!(kind, Kind::Lichen | Kind::Vein) {
                    existing(state)
                } else if info.has(states::WATER_SOURCE) {
                    WATERLOGGED
                } else {
                    0
                },
                growth: sculk::Growth {
                    convert: convert.contains(name),
                    prefer: prefer.contains(name),
                    inhibit: inhibit.contains(name),
                },
                attach,
                // These shapes provide complete attachment faces but shorter collisions.
                full_collision: attach == 63
                    && !matches!(
                        name,
                        "minecraft:snow"
                            | "minecraft:mud"
                            | "minecraft:honey_block"
                            | "minecraft:soul_sand"
                    ),
                sturdy,
                primary: [lichen_on.contains(name), vein_on.contains(name)],
                vein_target: info.has(states::REPLACEABLE)
                    && info.has(states::EMPTY | states::WATER_SOURCE)
                    && !fire.contains(name),
                vein_forbidden: matches!(
                    name,
                    "minecraft:sculk" | "minecraft:sculk_catalyst" | "minecraft:moving_piston"
                ),
            });
        }
        Ok(Self {
            states: states.into_boxed_slice(),
            lichen,
            sculk: sculk::Rules::load(data, blocks)?,
            vein,
            vines: [
                face("up")?,
                face("north")?,
                face("south")?,
                face("west")?,
                face("east")?,
            ],
            void_air: blocks.state_id("void_air", std::iter::empty::<(&str, &str)>())?,
        })
    }
}
