//! Stationary support shapes observed by simple block survival checks.

use super::{ATTACH, BlockState, CENTER_DOWN, CENTER_UP, PICKLE, STURDY, states};
use crate::simple_blocks::SIDES;

const TOP: u32 = CENTER_UP | PICKLE;
const BOTH: u32 = TOP | CENTER_DOWN;

fn property<'a>(s: BlockState<'a>, key: &str) -> &'a str {
    s.properties()
        .find_map(|(k, v)| (k == key).then_some(v))
        .unwrap_or("")
}

pub(crate) fn classify(name: &str, s: BlockState<'_>, info: states::Info) -> u32 {
    let up = info.has(states::UP);
    let down = info.has(states::DOWN);
    let mut bits = (u32::from(up) * TOP) | (u32::from(down) * CENTER_DOWN);
    let facing = property(s, "facing");
    let horizontal = SIDES.iter().position(|face| *face == facing);
    let sides = sides(name, s, horizontal, up && down);
    bits |= sides * (STURDY | ATTACH);
    if name.ends_with("_leaves") || name == "chorus_flower" {
        bits |= (15 * ATTACH) | PICKLE;
    }
    if sides != 0
        || name.ends_with("_stairs")
        || name.ends_with("_cauldron")
        || matches!(name, "hopper" | "bamboo" | "cauldron")
    {
        bits |= PICKLE;
    }
    if center_bottom(name, s) {
        bits |= CENTER_DOWN;
    }
    bits | partial(name, s, facing)
}

fn sides(name: &str, s: BlockState<'_>, face: Option<usize>, full: bool) -> u32 {
    if full || name == "composter" {
        return 15;
    }
    let Some(i) = face else {
        return 0;
    };
    let side = |turn: usize| 1 << ((i + turn) % 4);
    if name.ends_with("_stairs") {
        return match property(s, "shape") {
            "inner_left" => side(0) | side(3),
            "inner_right" => side(0) | side(1),
            "straight" => side(0),
            _ => 0,
        };
    }
    if name.ends_with("_door") {
        return side(match (property(s, "open"), property(s, "hinge")) {
            ("true", "left") => 3,
            ("true", _) => 1,
            _ => 2,
        });
    }
    if name.ends_with("_shelf")
        || name.ends_with("_trapdoor") && property(s, "open") == "true"
        || matches!(name, "ladder" | "piston" | "sticky_piston")
    {
        return side(2);
    }
    if name == "piston_head" {
        return side(0);
    }
    0
}

fn center_bottom(name: &str, s: BlockState<'_>) -> bool {
    if name.ends_with("_lantern") || name == "lantern" {
        return property(s, "hanging") == "false";
    }
    if name.ends_with("_head") || name.ends_with("_skull") {
        return !name.contains("_wall_") && name != "piston_head";
    }
    name.starts_with("potted_")
        || name.ends_with("_candle")
        || name.ends_with("_candle_cake")
        || name.ends_with("_chest")
        || name.ends_with("copper_golem_statue")
        || matches!(
            name,
            "azalea"
                | "flowering_azalea"
                | "brewing_stand"
                | "cactus"
                | "candle"
                | "candle_cake"
                | "chest"
                | "chorus_flower"
                | "dried_ghast"
                | "flower_pot"
                | "heavy_core"
                | "lily_pad"
                | "sea_pickle"
                | "turtle_egg"
        )
        || name == "hopper" && property(s, "facing") == "down"
        || name == "cake" && matches!(property(s, "bites"), "0" | "1" | "2" | "3")
        || name == "pitcher_crop" && property(s, "half") == "lower"
}

fn partial(name: &str, s: BlockState<'_>, facing: &str) -> u32 {
    if name.ends_with("_wall") {
        let connected = SIDES.into_iter().any(|key| property(s, key) != "none");
        return if connected || property(s, "up") == "true" {
            BOTH
        } else {
            0
        };
    }
    if name.ends_with("_anvil")
        || name.ends_with("_fence")
        || name.ends_with("_pane")
        || name.ends_with("_bars")
        || name.ends_with("_wall_hanging_sign")
        || matches!(
            name,
            "anvil" | "decorated_pot" | "dragon_egg" | "sniffer_egg"
        )
    {
        return BOTH;
    }
    if name.ends_with("_hanging_sign") {
        return if matches!(property(s, "rotation"), "0" | "4" | "8" | "12") {
            CENTER_DOWN
        } else {
            CENTER_UP | CENTER_DOWN
        };
    }
    if name.ends_with("_fence_gate") && property(s, "open") == "false" {
        return TOP;
    }
    if name.ends_with("_chain") && property(s, "axis") == "y"
        || (name.ends_with("_rod") || name == "lightning_rod") && matches!(facing, "up" | "down")
    {
        return BOTH;
    }
    if name.ends_with("_amethyst_bud") || matches!(name, "amethyst_cluster" | "ice_crystal") {
        return tip(facing);
    }
    match name {
        "piston_head" if matches!(facing, "up" | "down") => BOTH,
        "piston" | "sticky_piston" if !matches!(facing, "up" | "down") => BOTH,
        "end_portal_frame" if property(s, "eye") == "true" => TOP,
        "chorus_plant" => {
            (u32::from(property(s, "up") == "true") * TOP)
                | (u32::from(property(s, "down") == "true") * CENTER_DOWN)
        }
        "icicle" | "pointed_dripstone" | "sulfur_spike" if property(s, "thickness") == "tip" => {
            tip(property(s, "vertical_direction"))
        }
        "icicle" | "pointed_dripstone" | "sulfur_spike" => BOTH,
        "bell" => match property(s, "attachment") {
            "floor" => BOTH,
            "ceiling" => TOP,
            _ => 0,
        },
        "grindstone" => match property(s, "face") {
            "floor" => TOP,
            "ceiling" => PICKLE | CENTER_DOWN,
            _ => 0,
        },
        _ => 0,
    }
}

fn tip(direction: &str) -> u32 {
    match direction {
        "up" => CENTER_DOWN,
        "down" => TOP,
        _ => 0,
    }
}
