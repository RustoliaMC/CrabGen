//! Per-state properties used by 26.4 top-level placement predicates.
//!
//! The block report supplies names and properties. The game also uses
//! cached support shapes and a legacy solidity flag. Check these rules
//! against all states with PredicateVectors.java when updating the version.

use super::Error;
use crate::heightmaps::{self, Kind, Rules};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, BlockState, StateId},
};
use std::collections::BTreeSet;

pub(crate) const SOLID: u32 = 1;
pub(crate) const REPLACEABLE: u32 = 1 << 1;
pub(crate) const UP: u32 = 1 << 2;
pub(crate) const DOWN: u32 = 1 << 3;
pub(crate) const LIQUID: u32 = 1 << 4;
pub(crate) const EMPTY: u32 = 1 << 5;
pub(crate) const WATER: u32 = 1 << 6;
pub(crate) const WATER_SOURCE: u32 = 1 << 7;
pub(super) const LAVA: u32 = 1 << 8;
pub(crate) const AIR: u32 = 1 << 9;
const MUSHROOM: u32 = 1 << 10;
const NO_KELP: u32 = 1 << 11;
const ICE: u32 = 1 << 12;
pub(super) const CACTUS: u32 = 1 << 13;
pub(crate) const VEGETATION: u32 = 1 << 14;
pub(super) const CANE: u32 = 1 << 15;
pub(super) const ADJACENT_CANE: u32 = 1 << 16;
pub(super) const MANGROVE: u32 = 1 << 17;
const CORALS: u32 = 1 << 18;

const TAGS: [(&str, u32); 12] = [
    ("nylium", 1 << 19),
    ("supports_mangrove_propagule", MANGROVE),
    ("corals", CORALS),
    ("replaceable", REPLACEABLE),
    ("air", AIR),
    ("overrides_mushroom_light_requirement", MUSHROOM),
    ("cannot_support_kelp", NO_KELP),
    ("ice_crevasse_replaceables", ICE),
    ("supports_cactus", CACTUS),
    ("supports_vegetation", VEGETATION),
    ("supports_sugar_cane", CANE),
    ("supports_sugar_cane_adjacently", ADJACENT_CANE),
];

pub(super) fn tag_mask(name: &str) -> Result<u32, Error> {
    TAGS.iter()
        .find_map(|(tag, flag)| (*tag == name).then_some(*flag))
        .ok_or(Error::Field("placement block tag"))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Info {
    pub(crate) default: StateId,
    flags: u32,
}

impl Info {
    pub(crate) fn has(self, mask: u32) -> bool {
        self.flags & mask != 0
    }
}

#[derive(Debug)]
pub(crate) struct States(Box<[Info]>);

impl States {
    #[cfg(test)]
    pub(crate) fn from_test_flags(flags: &[u32]) -> Self {
        Self(
            flags
                .iter()
                .enumerate()
                .map(|(index, &flags)| Info {
                    default: StateId::new(u16::try_from(index).unwrap()),
                    flags,
                })
                .collect(),
        )
    }

    pub(crate) fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let rules = Rules::load(data, registry)?;
        let tags = TAGS
            .into_iter()
            .map(|(key, mask)| heightmaps::tag(data, registry, key).map(|members| (members, mask)))
            .collect::<Result<Vec<_>, _>>()?;
        let signs = heightmaps::tag(data, registry, "signs")?;
        let mut partial = BTreeSet::new();
        for group in [
            "walls",
            "all_hanging_signs",
            "doors",
            "candle_cakes",
            "fences",
            "leaves",
            "wooden_shelves",
            "lanterns",
            "chains",
            "bars",
            "lightning_rods",
            "cauldrons",
            "anvil",
            "speleothems",
            "banners",
            "pressure_plates",
            "beds",
            "fence_gates",
            "signs",
        ] {
            partial.extend(heightmaps::tag(data, registry, group)?);
        }
        let mut entries = Vec::with_capacity(registry.state_count());
        for number in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(number);
            let state = registry.state(id).ok_or(Error::UnknownState(id))?;
            let name = state.name();
            let block = name
                .strip_prefix("minecraft:")
                .ok_or(Error::Field("block namespace"))?;
            let default = registry
                .default_state(name)
                .ok_or(Error::UnknownState(id))?;
            let predicates = rules.predicates(id).ok_or(Error::UnknownState(id))?;
            let motion = predicates.matches(Kind::OceanFloor);
            let mut flags = faces(state, block, motion, partial.contains(name));
            if motion || signs.contains(name) || matches!(block, "bamboo_sapling" | "cobweb") {
                flags |= SOLID;
            }
            for (members, mask) in &tags {
                if members.contains(name) {
                    flags |= mask;
                }
            }
            flags |= fluid(state, block, predicates.has_fluid());
            if block == "cactus" {
                flags |= CACTUS;
            }
            entries.push(Info { default, flags });
        }
        Ok(Self(entries.into_boxed_slice()))
    }

    pub(crate) fn get(&self, id: StateId) -> Result<Info, Error> {
        self.0
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::UnknownState(id))
    }
}

fn fluid(state: BlockState<'_>, block: &str, has_fluid: bool) -> u32 {
    if !has_fluid {
        return EMPTY;
    }
    match block {
        "lava" => LAVA | LIQUID,
        "water" if !state.is_default() => WATER | LIQUID,
        "water" | "bubble_column" => WATER | WATER_SOURCE | LIQUID,
        _ => WATER | WATER_SOURCE,
    }
}

fn faces(state: BlockState<'_>, block: &str, motion: bool, partial: bool) -> u32 {
    let has = |key, value| state.properties().any(|pair| pair == (key, value));
    // These shapes cover one or both horizontal faces only in certain states.
    if block.ends_with("_slab") {
        return if has("type", "top") {
            UP
        } else if has("type", "bottom") {
            DOWN
        } else {
            UP | DOWN
        };
    }
    if block.ends_with("_stairs") || block.ends_with("_trapdoor") {
        return if has("open", "true") {
            0
        } else if has("half", "top") {
            UP
        } else {
            DOWN
        };
    }
    match block {
        "piston" | "sticky_piston" if has("extended", "false") => UP | DOWN,
        "piston" | "sticky_piston" if has("facing", "up") => DOWN,
        "piston" | "sticky_piston" if has("facing", "down") => UP,
        "piston_head" if has("facing", "up") => UP,
        "piston_head" if has("facing", "down") => DOWN,
        "piston" | "sticky_piston" | "piston_head" => 0,
        "pale_moss_carpet" if has("bottom", "false") => 0,
        "snow" if has("layers", "8") => UP | DOWN,
        "azalea" | "flowering_azalea" | "scaffolding" => UP,
        "snow"
        | "calibrated_sculk_sensor"
        | "campfire"
        | "comparator"
        | "composter"
        | "daylight_detector"
        | "dirt_path"
        | "enchanting_table"
        | "end_portal_frame"
        | "farmland"
        | "lectern"
        | "repeater"
        | "sculk_sensor"
        | "sculk_shrieker"
        | "soul_campfire"
        | "stonecutter"
        | "straw_bed" => DOWN,
        _ if block.ends_with("_carpet") => DOWN,
        _ if !motion || partial || irregular(block) => 0,
        _ => UP | DOWN,
    }
}

fn irregular(block: &str) -> bool {
    block.ends_with("glass_pane")
        || block.ends_with("chest")
        || block.ends_with("_coral")
        || block.ends_with("_coral_fan")
        || block.ends_with("_coral_wall_fan")
        || block.ends_with("_amethyst_bud")
        || matches!(
            block,
            "amethyst_cluster"
                | "bamboo"
                | "bell"
                | "brewing_stand"
                | "cactus"
                | "cake"
                | "conduit"
                | "decorated_pot"
                | "dragon_egg"
                | "dried_ghast"
                | "grindstone"
                | "hopper"
                | "moving_piston"
                | "sculk_vein"
                | "sniffer_egg"
                | "turtle_egg"
        )
}

/// Java's solid render predicate for a 26.4 block path and its support
/// flags. The path excludes the `minecraft:` namespace. Verified across
/// the complete registry by MineshaftBlockVectors.java.
pub(crate) fn solid_render(name: &str, info: Info) -> bool {
    info.has(UP) && info.has(DOWN) && !translucent(name)
}

fn translucent(name: &str) -> bool {
    name.ends_with("_stained_glass")
        || name.ends_with("shulker_box")
        || name.ends_with("copper_grate")
        || matches!(
            name,
            "glass"
                | "tinted_glass"
                | "ice"
                | "brittle_ice"
                | "frosted_ice"
                | "barrier"
                | "beacon"
                | "honey_block"
                | "mangrove_roots"
                | "slime_block"
                | "spawner"
                | "trial_spawner"
                | "vault"
                | "test_instance_block"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires CRABGEN_DATA and CRABGEN_PREDICATES from PredicateVectors.java"]
    fn stock_block_flags() {
        let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let registry = BlockRegistry::load(&data).unwrap();
        let states = States::load(&data, &registry).unwrap();
        let text =
            std::fs::read_to_string(std::env::var_os("CRABGEN_PREDICATES").unwrap()).unwrap();
        assert_eq!(text.lines().count(), registry.state_count());
        for (index, line) in text.lines().enumerate() {
            let (id, bits) = line.split_once(' ').unwrap();
            let id = StateId::new(id.parse().unwrap());
            assert_eq!(usize::from(id.get()), index);
            let state = registry.state(id).unwrap();
            assert_eq!(
                states.get(id).unwrap().flags & 511,
                bits.parse::<u32>().unwrap(),
                "state {id:?} {} {:?}",
                state.name(),
                state.properties().collect::<Vec<_>>()
            );
        }
    }
}
