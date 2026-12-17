//! State masks needed by patches, exposed pools and root systems.

use super::{BlockRegistry, DataPack, Error, StateId, heightmaps};
use crate::{decoration::states, feature_values::replace, multiface::support};

pub(super) const MOSS: u8 = 1;
pub(super) const CLAY: u8 = 2;
pub(super) const ROOT: u8 = 4;
pub(super) const TREE: u8 = 8;
pub(super) const AZALEA: u8 = 16;
const TAGS: [(&str, u8); 5] = [
    ("moss_replaceable", MOSS),
    ("lush_ground_replaceable", CLAY),
    ("azalea_root_replaceable", ROOT),
    ("replaceable_by_trees", TREE),
    ("azalea_grows_on", AZALEA),
];

#[derive(Debug, Clone, Copy)]
pub(super) struct Cell {
    pub(super) info: states::Info,
    flags: u8,
    support: u8,
    pub(super) wet: Option<StateId>,
}

impl Cell {
    pub(super) fn air(self) -> bool {
        self.info.has(states::AIR)
    }

    pub(super) fn member(self, tag: u8) -> bool {
        self.flags & tag != 0
    }

    pub(super) fn supports(self, face: u8) -> bool {
        self.support & (1 << face) != 0
    }
}

#[derive(Debug)]
pub(super) struct Palette {
    cells: Box<[Cell]>,
    pub(super) water: StateId,
    pub(super) lava: StateId,
}

impl Palette {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let states = states::States::load(data, blocks)?;
        let tags = TAGS
            .into_iter()
            .map(|(tag, flag)| Ok((heightmaps::tag(data, blocks, tag)?, flag)))
            .collect::<Result<Vec<_>, Error>>()?;
        let mut cells = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("block state"))?;
            let info = states.get(id)?;
            let mut flags = 0;
            for (names, flag) in &tags {
                if names.contains(state.name()) {
                    flags |= flag;
                }
            }
            let wet = if state
                .properties()
                .any(|pair| pair == ("waterlogged", "false"))
            {
                Some(replace(blocks, id, "waterlogged", "true")?)
            } else {
                None
            };
            cells.push(Cell {
                info,
                flags,
                wet,
                support: support::masks(state, info).1,
            });
        }
        Ok(Self {
            cells: cells.into_boxed_slice(),
            water: blocks.default_state("water").ok_or(Error::Field("water"))?,
            lava: blocks.default_state("lava").ok_or(Error::Field("lava"))?,
        })
    }

    pub(super) fn get(&self, id: StateId) -> Result<Cell, Error> {
        self.cells
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("live state"))
    }
}
