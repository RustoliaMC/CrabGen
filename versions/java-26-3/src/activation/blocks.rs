//! Bind supported vanilla state predicates once per verified registry.

use super::{Error, Rules};
use crate::PROFILE;
use crabgen_data::blocks::{BlockRegistry, BlockState, StateId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cell {
    Air,
    Solid,
    Gravel,
    Sand,
    Magma,
    Source,
    Lava,
    Dragging,
    Mushroom,
    Grass { snowy: bool },
    Snow,
    Ice,
    Lichen { attached: u8, wet: bool },
    Other,
}

impl Cell {
    pub(super) fn sturdy(self) -> bool {
        matches!(
            self,
            Self::Solid | Self::Gravel | Self::Sand | Self::Magma | Self::Ice | Self::Grass { .. }
        )
    }

    pub(super) fn contains_water_source(self) -> bool {
        matches!(
            self,
            Self::Source | Self::Dragging | Self::Lichen { wet: true, .. }
        )
    }

    fn classify(state: BlockState<'_>) -> Self {
        match state.name() {
            "minecraft:air" | "minecraft:cave_air" => Self::Air,
            "minecraft:gravel" => Self::Gravel,
            "minecraft:brown_mushroom" | "minecraft:red_mushroom" => Self::Mushroom,
            "minecraft:magma_block" => Self::Magma,
            "minecraft:water" if state.is_default() => Self::Source,
            "minecraft:lava" if state.is_default() => Self::Lava,
            "minecraft:glow_lichen" => lichen(state),
            "minecraft:ice" => Self::Ice,
            "minecraft:grass_block" => Self::Grass {
                snowy: state.properties().any(|pair| pair == ("snowy", "true")),
            },
            "minecraft:snow" => Self::Snow,
            // Only known full cubes with no relevant neighbor callback.
            "minecraft:stone"
            | "minecraft:deepslate"
            | "minecraft:tuff"
            | "minecraft:sandstone"
            | "minecraft:diorite"
            | "minecraft:granite"
            | "minecraft:andesite"
            | "minecraft:dirt"
            | "minecraft:clay"
            | "minecraft:coal_ore"
            | "minecraft:iron_ore"
            | "minecraft:packed_ice"
            | "minecraft:blue_ice"
            | "minecraft:lapis_ore"
            | "minecraft:copper_ore"
            | "minecraft:diamond_ore"
            | "minecraft:emerald_ore"
            | "minecraft:gold_ore"
            | "minecraft:redstone_ore"
            | "minecraft:deepslate_coal_ore"
            | "minecraft:deepslate_copper_ore"
            | "minecraft:deepslate_diamond_ore"
            | "minecraft:deepslate_emerald_ore"
            | "minecraft:deepslate_gold_ore"
            | "minecraft:deepslate_iron_ore"
            | "minecraft:deepslate_lapis_ore"
            | "minecraft:deepslate_redstone_ore"
            | "minecraft:nether_gold_ore"
            | "minecraft:nether_quartz_ore"
            | "minecraft:moss_block"
            | "minecraft:smooth_basalt"
            | "minecraft:calcite"
            | "minecraft:amethyst_block"
            | "minecraft:budding_amethyst"
            | "minecraft:sulfur"
            | "minecraft:cinnabar"
            | "minecraft:spruce_log" => Self::Solid,
            "minecraft:sand" => Self::Sand,
            _ => Self::Other,
        }
    }
}

fn lichen(state: BlockState<'_>) -> Cell {
    let mut attached = 0;
    let mut wet = false;
    for (key, value) in state.properties() {
        if value == "true" {
            match key {
                "west" => attached |= 1,
                "east" => attached |= 2,
                "north" => attached |= 4,
                "south" => attached |= 8,
                "down" => attached |= 16,
                "up" => attached |= 32,
                "waterlogged" => wet = true,
                _ => return Cell::Other,
            }
        }
    }
    if attached == 0 {
        return Cell::Other;
    }
    Cell::Lichen { attached, wet }
}

impl Rules {
    /// Compile the postprocessing rules for the verified Java 26.3 block report.
    ///
    /// # Errors
    /// Rejects a foreign or unbound registry, or an invalid state index.
    pub fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        if blocks.data_version() != Some(PROFILE.data_version) {
            return Err(Error::Registry);
        }
        let mut states = Vec::with_capacity(blocks.state_count());
        let mut dragging = None;
        let mut dry_lichen = [None; 64];
        let mut supports = Vec::with_capacity(blocks.state_count());
        for index in 0..blocks.state_count() {
            let id = StateId::new(u16::try_from(index).map_err(|_| Error::Registry)?);
            let state = blocks.state(id).ok_or(Error::Registry)?;
            if state.name() == "minecraft:bubble_column"
                && state.properties().any(|pair| pair == ("drag", "true"))
            {
                dragging = Some(id);
            }
            // Only columns created by this pass have known support. An
            // existing bubble column remains outside the verified subset.
            let cell = Cell::classify(state);
            if let Cell::Lichen {
                attached,
                wet: false,
            } = cell
            {
                dry_lichen[usize::from(attached)] = Some(id);
            }
            states.push(cell);
            supports.push(super::mushrooms::Support::of(state.name()));
        }
        Ok(Self {
            states,
            supports,
            dry_lichen,
            polished_tuff: blocks.default_state("minecraft:polished_tuff"),
            water: Some(super::water::Palette::load(blocks)?),
            air: blocks
                .default_state("minecraft:air")
                .ok_or(Error::Registry)?,
            dragging: dragging.ok_or(Error::Registry)?,
        })
    }
}
