//! Tree tags and leaf distance variants indexed by absolute block state ID.

use super::{BlockRegistry, DataPack, Error, StateId, heightmaps};
use crate::{decoration::states, feature_values::replace};

const VALID: u8 = 1;
const LOG: u8 = 2;
const SOIL: u8 = 4;
const LEAF: u8 = 8;
const SOLID: u8 = 16;
const PERSISTENT: u8 = 32;
const VINE: u8 = 64;
const FALLING_SEDIMENT: u8 = 128;
const TAGS: [(&str, u8); 5] = [
    ("air", VALID),
    ("replaceable_by_trees", VALID),
    ("logs", LOG),
    ("cannot_replace_below_tree_trunk", SOIL),
    ("leaves", LEAF),
];

#[derive(Debug, Clone, Copy)]
pub(super) struct Cell {
    pub(super) info: states::Info,
    flags: u8,
    pub(super) distance: u8,
    // Nonzero only on two-block flowers and ferns, pointing at the other half.
    pub(super) partner_y: i8,
    pub(super) variants: [StateId; 6],
}

impl Cell {
    pub(super) fn air(self) -> bool {
        self.info.has(states::AIR)
    }
    pub(super) fn solid(self) -> bool {
        self.flags & SOLID != 0
    }
    pub(super) fn valid(self) -> bool {
        self.flags & VALID != 0
    }
    pub(super) fn leaf_space(self) -> bool {
        self.flags & (VALID | PERSISTENT) == VALID
    }
    pub(super) fn vine(self) -> bool {
        self.flags & VINE != 0
    }
    pub(super) fn free(self) -> bool {
        self.flags & (VALID | LOG) != 0
    }
    pub(super) fn protect_soil(self) -> bool {
        self.flags & SOIL != 0
    }
    pub(super) fn leaf(self) -> bool {
        self.flags & LEAF != 0
    }
    pub(super) fn falling_sediment(self) -> bool {
        self.flags & FALLING_SEDIMENT != 0
    }
    pub(super) fn source(self) -> bool {
        self.info.has(states::WATER_SOURCE)
    }
}

#[derive(Debug)]
pub(super) struct Rules {
    pub(super) dirt: StateId,
    pub(super) air: StateId,
    pub(super) water: StateId,
    pub(super) vine: StateId,
    cells: Box<[Cell]>,
}

impl Rules {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let states = states::States::load(data, blocks)?;
        let tags = TAGS
            .into_iter()
            .map(|(tag, flag)| Ok((heightmaps::tag(data, blocks, tag)?, flag)))
            .collect::<Result<Vec<_>, Error>>()?;
        let mut cells = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("state"))?;
            let mut flags = 0;
            if matches!(
                state.name(),
                "minecraft:gravel" | "minecraft:sand" | "minecraft:red_sand"
            ) {
                flags |= FALLING_SEDIMENT;
            }
            if state.name() == "minecraft:vine" {
                flags |= VINE;
            }
            let info = states.get(id)?;
            if states::solid_render(state.name().trim_start_matches("minecraft:"), info) {
                flags |= SOLID;
            }
            for (names, flag) in &tags {
                if names.contains(state.name()) {
                    flags |= flag;
                }
            }
            let mut variants = [id; 6];
            let distance = if flags & LEAF != 0 {
                if state.properties().any(|p| p == ("persistent", "true")) {
                    flags |= PERSISTENT;
                }
                for (cell, v) in variants.iter_mut().zip(["1", "2", "3", "4", "5", "6"]) {
                    *cell = replace(blocks, id, "distance", v)?;
                }
                state
                    .properties()
                    .find(|(k, _)| *k == "distance")
                    .and_then(|(_, v)| v.parse::<u8>().ok())
                    .filter(|n| (1..=7).contains(n))
                    .ok_or(Error::Field("leaf distance"))?
            } else if flags & LOG != 0 {
                0
            } else {
                7
            };
            let partner_y = if matches!(
                state.name(),
                "minecraft:tall_grass"
                    | "minecraft:large_fern"
                    | "minecraft:lilac"
                    | "minecraft:peony"
                    | "minecraft:sunflower"
                    | "minecraft:rose_bush"
            ) {
                if state.properties().any(|p| p == ("half", "lower")) {
                    1
                } else {
                    -1
                }
            } else {
                0
            };
            cells.push(Cell {
                partner_y,
                info,
                flags,
                distance,
                variants,
            });
        }
        Ok(Self {
            air: blocks.default_state("air").ok_or(Error::Field("air"))?,
            dirt: blocks.default_state("dirt").ok_or(Error::Field("dirt"))?,
            water: blocks.default_state("water").ok_or(Error::Field("water"))?,
            vine: blocks.default_state("vine").ok_or(Error::Field("vine"))?,
            cells: cells.into_boxed_slice(),
        })
    }

    pub(super) fn get(&self, id: StateId) -> Result<Cell, Error> {
        self.cells
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("live state ID"))
    }
}
