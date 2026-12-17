//! Empty collision and upper center support in a stationary block view.
use super::{BlockRegistry, DataPack, Error, Kind, StateId, heightmaps};
use crate::{decoration::states, population_rules};
use crabgen_data::blocks::BlockState;

#[derive(Debug, Clone, Copy)]
pub(super) struct Flags {
    pub available: bool,
    pub supports: bool,
}

pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Box<[Flags]>, Error> {
    let states = states::States::load(data, blocks)?;
    let heights = heightmaps::Rules::load(data, blocks)?;
    let mut flags = Vec::with_capacity(blocks.state_count());
    for number in (0..=u16::MAX).take(blocks.state_count()) {
        let id = StateId::new(number);
        let state = blocks.state(id).ok_or(Error::Field("state"))?;
        let motion = heights
            .predicates(id)
            .ok_or(Error::Field("motion"))?
            .matches(Kind::OceanFloor);
        let info = states.get(id)?;
        flags.push(Flags {
            available: info.has(states::AIR) || population_rules::no_collision(state, motion),
            supports: info.has(states::UP) || center(state),
        });
    }
    Ok(flags.into_boxed_slice())
}

fn center(state: BlockState<'_>) -> bool {
    // Additional faces that support the torch's center but lack a full
    // sturdy face. Leaf collision alone is insufficient for a torch.
    let name = state.name().trim_start_matches("minecraft:");
    let has = |key, value| state.properties().any(|p| p == (key, value));
    if name.ends_with("_wall") {
        return has("up", "true")
            || ["east", "west", "north", "south"]
                .into_iter()
                .any(|side| !has(side, "none"));
    }
    if name.ends_with("_fence_gate") {
        return has("open", "false");
    }
    if name.ends_with("_chain") {
        return has("axis", "y");
    }
    if name.ends_with("_hanging_sign") {
        return name.ends_with("_wall_hanging_sign")
            || !["0", "4", "8", "12"]
                .into_iter()
                .any(|r| has("rotation", r));
    }
    if name.ends_with("_fence") || name.ends_with("_bars") || name.ends_with("_pane") {
        return true;
    }
    if name.ends_with("lightning_rod") || name == "end_rod" {
        return has("facing", "up") || has("facing", "down");
    }
    if name.ends_with("_amethyst_bud") {
        return has("facing", "down");
    }
    match name {
        "anvil" | "chipped_anvil" | "damaged_anvil" | "decorated_pot" | "dragon_egg"
        | "sniffer_egg" => true,
        "bell" => has("attachment", "floor") || has("attachment", "ceiling"),
        "chorus_plant" => has("up", "true"),
        "end_portal_frame" => has("eye", "true"),
        "grindstone" => has("face", "floor"),
        "piston" | "sticky_piston" => !has("facing", "up"),
        "piston_head" | "ice_crystal" | "amethyst_cluster" => has("facing", "down"),
        "pointed_dripstone" | "icicle" | "sulfur_spike" => {
            !has("vertical_direction", "up") || !has("thickness", "tip")
        }
        _ => false,
    }
}
