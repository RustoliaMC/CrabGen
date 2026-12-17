//! Spawn predicates for an empty block view. The stock probe checks all
//! states and all 19 creature types, including their special-case hazards.

use super::{Bounds, Creature, DataPack, Error, Pos, StateId, heightmaps};
use crate::{heightmaps::Kind, spawn};
use crabgen_data::blocks::{BlockRegistry, BlockState};

const PATH: u8 = 1;
const NO_COLLISION: u8 = 2;
const FULL: u8 = 4;
const LIQUID: u8 = 8;

const fn mask(kind: Creature) -> u32 {
    1 << (kind as u32)
}

const ALL: u32 = (1 << 19) - 1;
const ALTERNATE: u32 = 1 << 19;
const SPECIAL: [(Creature, &str); 11] = [
    (Creature::Armadillo, "armadillo_spawnable_on"),
    (Creature::Camel, "camels_spawnable_on"),
    (Creature::Fox, "foxes_spawnable_on"),
    (Creature::Frog, "frogs_spawnable_on"),
    (Creature::Goat, "goats_spawnable_on"),
    (Creature::Mooshroom, "mooshrooms_spawnable_on"),
    (Creature::Parrot, "parrots_spawnable_on"),
    (Creature::Rabbit, "rabbits_spawnable_on"),
    (Creature::Turtle, "sand"),
    (Creature::Wolf, "wolves_spawnable_on"),
    (Creature::PolarBear, "polar_bears_spawnable_on_alternate"),
];

#[derive(Clone, Copy, Debug)]
pub(super) struct Cell {
    pub(super) flags: u8,
    pub(super) ground: u32,
    pub(super) empty: u32,
    supports: u32,
    inset: u8,
}

impl Cell {
    pub(super) fn path(self) -> bool {
        self.flags & PATH != 0
    }
    pub(super) fn liquid(self) -> bool {
        self.flags & LIQUID != 0
    }
    pub(super) fn ground(self, kind: Creature) -> bool {
        self.ground & mask(kind) != 0
    }
    pub(super) fn empty(self, kind: Creature) -> bool {
        self.empty & mask(kind) != 0
    }
    pub(super) fn supports(self, kind: Creature, alternate: bool) -> bool {
        self.supports & if alternate { ALTERNATE } else { mask(kind) } != 0
    }

    pub(super) fn collides(self, [x, _, z]: Pos, bounds: Bounds) -> bool {
        if self.flags & NO_COLLISION != 0 {
            return false;
        }
        let edge = f64::from(self.inset) / 16.;
        [x, z].into_iter().zip([0, 2]).all(|(coordinate, axis)| {
            let start = f64::from(coordinate);
            bounds.max[axis] > start + edge && bounds.min[axis] < start + 1.0 - edge
        })
    }
}

pub(super) fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Box<[Cell]>, Error> {
    let heights = heightmaps::Rules::load(data, registry)?;
    let animals = heightmaps::tag(data, registry, "animals_spawnable_on")?;
    let prevent = heightmaps::tag(data, registry, "prevent_mob_spawning_inside")?;
    let mut ordinary = ALL;
    let mut tags = Vec::new();
    for (kind, tag) in SPECIAL {
        let bit = if kind == Creature::PolarBear {
            ALTERNATE
        } else {
            mask(kind)
        };
        ordinary &= !bit;
        tags.push((heightmaps::tag(data, registry, tag)?, bit));
    }
    tags.push((animals, ordinary));
    let mut cells = Vec::with_capacity(registry.state_count());
    for number in (0..=u16::MAX).take(registry.state_count()) {
        let id = StateId::new(number);
        let state = registry.state(id).ok_or(Error::Registry("block state"))?;
        let traits = heights.predicates(id).ok_or(Error::Registry("motion"))?;
        let name = state
            .name()
            .strip_prefix("minecraft:")
            .ok_or(Error::Registry("block name"))?;
        let motion = traits.matches(Kind::OceanFloor);
        let top = spawn::full_top(state, motion);
        let flags = flags(state, name, motion, top);
        let supports = tags
            .iter()
            .filter(|(names, _)| names.contains(state.name()))
            .fold(0, |bits, (_, bit)| bits | bit);
        let empty = if flags & FULL != 0 || traits.has_fluid() || prevent.contains(state.name()) {
            0
        } else {
            empty(state, name)
        };
        cells.push(Cell {
            flags,
            supports,
            ground: ground(state, name, top),
            empty,
            inset: match name {
                "cactus" | "honey_block" => 1,
                "flower_pot" | "turtle_egg" => 5,
                _ => 0,
            },
        });
    }
    Ok(cells.into_boxed_slice())
}

pub(crate) fn no_collision(state: BlockState<'_>, motion: bool) -> bool {
    let name = state.name().trim_start_matches("minecraft:");
    flags(state, name, motion, spawn::full_top(state, motion)) & NO_COLLISION != 0
}

fn flags(state: BlockState<'_>, name: &str, motion: bool, top: bool) -> u8 {
    let has = |key, value| state.properties().any(|pair| pair == (key, value));
    if name == "lava" {
        return LIQUID | NO_COLLISION;
    }
    if matches!(name, "water" | "bubble_column") {
        return LIQUID | NO_COLLISION | PATH;
    }
    if name == "snow" {
        return match state.properties().find(|(k, _)| *k == "layers") {
            Some((_, "1")) => NO_COLLISION | PATH,
            Some((_, "2" | "3" | "4")) => PATH,
            _ => 0,
        };
    }
    if name.ends_with("door") {
        return if has("open", "true") { PATH } else { 0 };
    }
    if name.ends_with("_fence_gate") {
        return if has("open", "true") {
            PATH | NO_COLLISION
        } else {
            0
        };
    }
    if name.ends_with("_wall")
        && has("up", "false")
        && ["north", "south", "west", "east"]
            .iter()
            .all(|key| has(key, "none"))
    {
        return NO_COLLISION;
    }
    if name == "moving_piston" {
        return NO_COLLISION;
    }
    if top
        && !name.ends_with("_stairs")
        && (!name.ends_with("_slab") || has("type", "double"))
        && !matches!(
            name,
            "azalea" | "flowering_azalea" | "scaffolding" | "piston_head"
        )
        && !has("extended", "true")
    {
        return FULL;
    }
    if name.ends_with("_banner")
        || name.ends_with("_coral")
        || name.ends_with("_fan")
        || name.ends_with("_pressure_plate")
        || name == "sculk_vein"
        || (name.ends_with("_hanging_sign") && !name.ends_with("_wall_hanging_sign"))
    {
        return PATH | NO_COLLISION;
    }
    if motion {
        return if name.ends_with("_amethyst_bud")
            || matches!(
                name,
                "amethyst_cluster"
                    | "daylight_detector"
                    | "honey_block"
                    | "sculk_shrieker"
                    | "turtle_egg"
            ) {
            PATH
        } else {
            0
        };
    }
    non_motion_flags(state, name)
}

fn non_motion_flags(state: BlockState<'_>, name: &str) -> u8 {
    let has = |key, value| state.properties().any(|pair| pair == (key, value));
    if name.ends_with("_head")
        || name.ends_with("_skull")
        || name.ends_with("copper_golem_statue")
        || name.starts_with("potted_")
        || matches!(
            name,
            "azalea"
                | "flowering_azalea"
                | "chorus_plant"
                | "cocoa"
                | "end_rod"
                | "flower_pot"
                | "heavy_core"
                | "sea_pickle"
                | "shelf_mushroom"
        )
    {
        return 0;
    }
    if name.ends_with("candle")
        || (name.ends_with("_carpet") && !has("bottom", "false"))
        || matches!(
            name,
            "comparator" | "ice_crystal" | "ladder" | "lily_pad" | "repeater" | "scaffolding"
        )
        || (name == "big_dripleaf" && !has("tilt", "full"))
        || (name == "pitcher_crop" && has("half", "lower"))
    {
        return PATH;
    }
    PATH | NO_COLLISION
}

fn ground(state: BlockState<'_>, name: &str, top: bool) -> u32 {
    let has = |key, value| state.properties().any(|pair| pair == (key, value));
    if name.ends_with("_leaves") {
        return mask(Creature::Parrot);
    }
    if matches!(name, "ice" | "frosted_ice" | "brittle_ice") {
        return mask(Creature::PolarBear);
    }
    if matches!(name, "mud" | "soul_sand") || (name == "snow" && has("layers", "8")) {
        return ALL;
    }
    if !top
        || name.ends_with("_trapdoor")
        || name.ends_with("_glass")
        || name.ends_with("copper_grate")
        || name.ends_with("_froglight")
        || matches!(
            name,
            "scaffolding"
                | "glass"
                | "chorus_flower"
                | "barrier"
                | "bedrock"
                | "beacon"
                | "glowstone"
                | "magma_block"
                | "sea_lantern"
                | "shroomlight"
        )
        || (name == "respawn_anchor" && has("charges", "4"))
        || (matches!(name, "copper_bulb" | "waxed_copper_bulb") && has("lit", "true"))
    {
        return 0;
    }
    ALL
}

fn empty(state: BlockState<'_>, name: &str) -> u32 {
    if name.ends_with("_button")
        || name.ends_with("_pressure_plate")
        || name.ends_with("lightning_rod")
    {
        return 0;
    }
    match name {
        "sweet_berry_bush" => mask(Creature::Fox),
        "powder_snow" => mask(Creature::PolarBear),
        "campfire" | "soul_campfire" if state.properties().any(|pair| pair == ("lit", "true")) => 0,
        "cactus"
        | "calibrated_sculk_sensor"
        | "comparator"
        | "daylight_detector"
        | "fire"
        | "lava_cauldron"
        | "lectern"
        | "lever"
        | "redstone_torch"
        | "redstone_wall_torch"
        | "redstone_wire"
        | "repeater"
        | "sculk_sensor"
        | "soul_fire"
        | "trapped_chest"
        | "tripwire_hook"
        | "wither_rose" => 0,
        _ => ALL,
    }
}
