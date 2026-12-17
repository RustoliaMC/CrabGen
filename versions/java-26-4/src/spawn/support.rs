//! Collision and fluid checks for the normal global spawn candidate scan.

use super::Error;
use crate::heightmaps::{self, Kind};
use crabgen_data::blocks::{BlockRegistry, BlockState, StateId};

#[derive(Debug, Clone, Copy)]
pub(super) struct Floor {
    pub(super) fluid: bool,
    pub(super) full_top: bool,
}

pub(super) fn load(
    blocks: &BlockRegistry,
    heights: &heightmaps::Rules,
) -> Result<Box<[Floor]>, Error> {
    let mut out = Vec::with_capacity(blocks.state_count());
    for number in (0..=u16::MAX).take(blocks.state_count()) {
        let id = StateId::new(number);
        let state = blocks
            .state(id)
            .ok_or(heightmaps::Error::UnknownState(id))?;
        let tags = heights
            .predicates(id)
            .ok_or(heightmaps::Error::UnknownState(id))?;
        out.push(Floor {
            fluid: tags.has_fluid(),
            full_top: full_top(state, tags.matches(Kind::OceanFloor)),
        });
    }
    Ok(out.into_boxed_slice())
}

pub(super) fn scan(
    motion: i32,
    surface: i32,
    floor: i32,
    mut at: impl FnMut(i32) -> Floor,
) -> Option<i32> {
    // The supplied heights are first available Y. The game starts one
    // above the motion-blocking top, exactly this first available Y.
    if motion <= -64 || (surface <= motion && surface > floor) {
        return None;
    }
    for y in (-64..=motion.min(319)).rev() {
        let candidate = at(y);
        if candidate.fluid {
            break;
        }
        if candidate.full_top {
            return Some(y + 1);
        }
    }
    None
}

// Derive Block.isFaceFull(collisionShape, UP) for a stationary world.
// This differs from placement sturdiness for leaves and layered snow.
pub(crate) fn full_top(state: BlockState<'_>, motion: bool) -> bool {
    let name = state.name().trim_start_matches("minecraft:");
    let has = |key, value| state.properties().any(|pair| pair == (key, value));
    if name.ends_with("_slab") {
        return !has("type", "bottom");
    }
    if name.ends_with("_stairs") {
        return has("half", "top");
    }
    if name.ends_with("_trapdoor") {
        return has("half", "top") && has("open", "false");
    }
    match name {
        "piston" | "sticky_piston" => return has("extended", "false") || has("facing", "down"),
        "piston_head" => return has("facing", "up"),
        "azalea" | "flowering_azalea" | "chorus_flower" | "scaffolding" => return true,
        _ => (),
    }
    motion && !partial(name)
}

fn partial(name: &str) -> bool {
    const PARTIAL: &[&str] = &[
        "_shelf",
        "_fence",
        "_wall",
        "_door",
        "_pane",
        "_carpet",
        "_bed",
        "_button",
        "_gate",
        "_sign",
        "_pressure_plate",
        "_banner",
        "_cake",
        "_bars",
        "_chest",
        "_chain",
        "_cauldron",
        "_amethyst_bud",
        "_coral",
        "_fan",
        "_rod",
        "_campfire",
        "_anvil",
        "copper_lantern",
    ];
    PARTIAL.iter().any(|suffix| name.ends_with(suffix))
        || matches!(
            name,
            "amethyst_cluster"
                | "anvil"
                | "bamboo"
                | "bell"
                | "brewing_stand"
                | "cactus"
                | "cake"
                | "calibrated_sculk_sensor"
                | "campfire"
                | "cauldron"
                | "chest"
                | "composter"
                | "conduit"
                | "daylight_detector"
                | "decorated_pot"
                | "dirt_path"
                | "dragon_egg"
                | "dried_ghast"
                | "enchanting_table"
                | "end_portal_frame"
                | "farmland"
                | "grindstone"
                | "honey_block"
                | "hopper"
                | "icicle"
                | "lantern"
                | "lectern"
                | "moving_piston"
                | "mud"
                | "pointed_dripstone"
                | "sculk_sensor"
                | "sculk_shrieker"
                | "sculk_vein"
                | "sniffer_egg"
                | "soul_lantern"
                | "soul_sand"
                | "stonecutter"
                | "sulfur_spike"
                | "turtle_egg"
        )
}
