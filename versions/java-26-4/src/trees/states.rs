//! Tree tags and leaf distance variants indexed by absolute block state ID.

use super::{BlockRegistry, DataPack, Error, StateId, heightmaps};
use crate::{decoration::states, feature_values::replace};

const VALID: u16 = 1;
const LOG: u16 = 2;
const SOIL: u16 = 4;
const LEAF: u16 = 8;
const SOLID: u16 = 16;
const PERSISTENT: u16 = 32;
const VINE: u16 = 64;
const FALLING_SEDIMENT: u16 = 128;
const MUSHROOM: u16 = 256;
const RED_FLOOR: u16 = 512;
const BROWN_FLOOR: u16 = 1024;
const PODZOL: u16 = 2048;
const ROOT: u16 = 4096;
const STEM: u16 = 8192;
const MUDDY: u16 = 16384;
const PROPAGULE_SUPPORT: u16 = 32768;
const TAGS: [(&str, u16); 12] = [
    ("mangrove_roots_can_grow_through", ROOT),
    ("mangrove_logs_can_grow_through", STEM),
    ("supports_hanging_mangrove_propagule", PROPAGULE_SUPPORT),
    ("beneath_tree_podzol_replaceable", PODZOL),
    ("air", VALID),
    ("replaceable_by_trees", VALID),
    ("logs", LOG),
    ("cannot_replace_below_tree_trunk", SOIL),
    ("leaves", LEAF),
    ("replaceable_by_mushrooms", MUSHROOM),
    ("huge_red_mushroom_can_place_on", RED_FLOOR),
    ("huge_brown_mushroom_can_place_on", BROWN_FLOOR),
];

#[derive(Debug, Clone, Copy)]
pub(super) struct Cell {
    pub(super) info: states::Info,
    flags: u16,
    pub(super) attachment: u8,
    pub(super) vine_mask: u8,
    pub(super) hanging: bool,
    pub(super) distance: u8,
    // Nonzero only on two-block flowers and ferns, pointing at the other half.
    pub(super) partner_y: i8,
    pub(super) variants: [StateId; 6],
}

impl Cell {
    pub(super) fn root_space(self) -> bool {
        self.flags & (VALID | ROOT) != 0
    }
    pub(super) fn mangrove_space(self) -> bool {
        self.flags & (VALID | STEM) != 0
    }
    pub(super) fn muddy(self) -> bool {
        self.flags & MUDDY != 0
    }
    pub(super) fn supports_propagule(self) -> bool {
        self.flags & PROPAGULE_SUPPORT != 0
    }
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
    pub(super) fn log(self) -> bool {
        self.flags & LOG != 0
    }
    pub(super) fn protect_soil(self) -> bool {
        self.flags & SOIL != 0
    }
    pub(super) fn leaf(self) -> bool {
        self.flags & LEAF != 0
    }
    pub(super) fn podzol_space(self) -> bool {
        self.flags & PODZOL != 0
    }
    pub(super) fn mushroom_space(self) -> bool {
        self.air() || self.flags & MUSHROOM != 0
    }
    pub(super) fn mushroom_floor(self, red: bool) -> bool {
        self.flags & (if red { RED_FLOOR } else { BROWN_FLOOR }) != 0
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
    pub(super) roots: StateId,
    pub(super) propagule: StateId,
    pub(super) carpet: StateId,
    pub(super) heart: StateId,
    pub(super) moss: super::moss::MossEdges,
    pub(super) shelves: super::shelves::Shelves,
    pub(super) dirt: StateId,
    pub(super) air: StateId,
    pub(super) water: StateId,
    pub(super) vine: StateId,
    pub(super) vines: [StateId; 32],
    cells: Box<[Cell]>,
}

fn partner_y(state: crabgen_data::blocks::BlockState<'_>) -> i8 {
    if !matches!(
        state.name(),
        "minecraft:tall_grass"
            | "minecraft:large_fern"
            | "minecraft:lilac"
            | "minecraft:peony"
            | "minecraft:sunflower"
            | "minecraft:rose_bush"
    ) {
        return 0;
    }
    if state.properties().any(|p| p == ("half", "lower")) {
        1
    } else {
        -1
    }
}

fn distances(
    blocks: &BlockRegistry,
    state: crabgen_data::blocks::BlockState<'_>,
    flags: &mut u16,
) -> Result<(u8, [StateId; 6]), Error> {
    let id = state.id();
    let mut variants = [id; 6];
    let distance = if *flags & LEAF != 0 {
        if state.properties().any(|p| p == ("persistent", "true")) {
            *flags |= PERSISTENT;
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
    } else if *flags & LOG != 0 {
        0
    } else {
        7
    };
    Ok((distance, variants))
}

impl Rules {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let states = states::States::load(data, blocks)?;
        let tags = TAGS
            .into_iter()
            .map(|(tag, flag)| Ok((heightmaps::tag(data, blocks, tag)?, flag)))
            .collect::<Result<Vec<_>, Error>>()?;
        let mut cells = Vec::with_capacity(blocks.state_count());
        let mut vines = [None; 32];
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("state"))?;
            let mut flags = 0;
            if matches!(
                state.name(),
                "minecraft:mud" | "minecraft:muddy_mangrove_roots"
            ) {
                flags |= MUDDY;
            }
            if matches!(
                state.name(),
                "minecraft:gravel" | "minecraft:sand" | "minecraft:red_sand"
            ) {
                flags |= FALLING_SEDIMENT;
            }
            let mut vine_mask = 0;
            if state.name() == "minecraft:vine" {
                flags |= VINE;
                vine_mask = super::vines::mask(state);
                vines[usize::from(vine_mask)] = Some(id);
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
            let (distance, variants) = distances(blocks, state, &mut flags)?;
            cells.push(Cell {
                hanging: state.name() == "minecraft:mangrove_propagule"
                    && state.properties().any(|p| p == ("hanging", "true")),
                info,
                flags,
                attachment: crate::multiface::support::masks(state, info).0,
                vine_mask,
                distance,
                partner_y: partner_y(state),
                variants,
            });
        }
        Ok(Self {
            roots: blocks
                .default_state("mangrove_roots")
                .ok_or(Error::Field("roots"))?,
            propagule: blocks
                .default_state("mangrove_propagule")
                .ok_or(Error::Field("propagule"))?,
            carpet: blocks
                .default_state("moss_carpet")
                .ok_or(Error::Field("moss carpet"))?,
            heart: blocks
                .default_state("creaking_heart")
                .ok_or(Error::Field("creaking heart"))?,
            moss: super::moss::MossEdges::resolve(blocks)?,
            shelves: super::shelves::Shelves::resolve(blocks)?,
            vines: vines
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or(Error::Field("vine faces"))?
                .try_into()
                .map_err(|_| Error::Field("vine state count"))?,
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
