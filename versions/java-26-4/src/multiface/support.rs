//! Face masks in `Direction.values()` order. Multiface attachment accepts a
//! full support shape or a full collision shape. Sculk's corner check uses
//! just the former.

use super::{DOWN, EAST, Face, NORTH, SOUTH, UP, WEST};
use crate::decoration::states;
use crabgen_data::blocks::BlockState;

const ALL: u8 = 63;

fn turn(facing: Face, left: bool) -> u8 {
    let clockwise = match facing {
        NORTH => EAST,
        EAST => SOUTH,
        SOUTH => WEST,
        _ => NORTH,
    };
    if left {
        clockwise.opposite()
    } else {
        clockwise
    }
    .bit()
}

fn horizontal(name: &str, state: BlockState<'_>) -> u8 {
    let value = |key| {
        state
            .properties()
            .find_map(|(k, v)| (k == key).then_some(v))
    };
    let facing = match value("facing") {
        Some("north") => NORTH,
        Some("south") => SOUTH,
        Some("east") => EAST,
        Some("west") => WEST,
        _ => return 0,
    };
    if name.ends_with("_stairs") {
        return match value("shape") {
            Some("straight") => facing.bit(),
            Some("inner_left") => facing.bit() | turn(facing, true),
            Some("inner_right") => facing.bit() | turn(facing, false),
            _ => 0,
        };
    }
    if name.ends_with("_door") && value("open") == Some("true") {
        return turn(facing, value("hinge") == Some("left"));
    }
    if name == "piston_head" {
        return facing.bit();
    }
    if matches!(name, "ladder" | "sticky_piston" | "piston")
        || name.ends_with("_door")
        || name.ends_with("_shelf")
        || (name.ends_with("_trapdoor") && value("open") == Some("true"))
    {
        return facing.opposite().bit();
    }
    0
}

pub(crate) fn masks(state: BlockState<'_>, info: states::Info) -> (u8, u8) {
    let name = state.name().trim_start_matches("minecraft:");
    if name.ends_with("_leaves") || name == "chorus_flower" {
        return (ALL, 0);
    }
    if info.has(states::UP) && info.has(states::DOWN) {
        return (ALL, ALL);
    }
    if name == "composter" {
        let mask = ALL ^ UP.bit();
        return (mask, mask);
    }
    let mut mask = horizontal(name, state);
    if info.has(states::UP) {
        mask |= UP.bit();
    }
    if info.has(states::DOWN) {
        mask |= DOWN.bit();
    }
    (mask, mask)
}
