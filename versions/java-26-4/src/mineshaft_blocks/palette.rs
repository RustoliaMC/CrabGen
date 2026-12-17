//! Compile support, fluid and shape predicates and rotated dry outputs.

use super::{
    BlockRegistry, DataPack, Error, StateId,
    decoration::{self, states},
};
use crate::{
    simple_blocks::support::{CENTER_DOWN, STURDY, faces::classify},
    templates::{Mirror, Rotation, Transform},
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Wood {
    pub log: StateId,
    pub planks: StateId,
    pub fence: StateId,
    pub left: [StateId; 4],
    pub right: [StateId; 4],
}

#[derive(Debug)]
pub(super) struct Palette {
    pub oak: Wood,
    pub dark: Wood,
    pub cave: StateId,
    pub air: StateId,
    pub chain: StateId,
    pub lava: StateId,
    pub spawner: StateId,
    pub web: StateId,
    pub rail: [StateId; 4],
    pub cross_rail: [StateId; 4],
    pub torch_front: [StateId; 4],
    pub torch_back: [StateId; 4],
    materials: Box<[Material]>,
}

fn default(blocks: &BlockRegistry, name: &str) -> Result<StateId, Error> {
    Ok(blocks.state_id(name, std::iter::empty::<(&str, &str)>())?)
}

fn oriented(
    blocks: &BlockRegistry,
    name: &str,
    key: &str,
    value: &str,
) -> Result<[StateId; 4], Error> {
    let base = default(blocks, name)?;
    let state = blocks.state(base).ok_or(Error::Field("state"))?;
    let id = blocks.state_id(
        name,
        state
            .properties()
            .map(|(k, v)| (k, if k == key { value } else { v })),
    )?;
    let transform = |mirror, rotation| {
        Transform {
            mirror,
            rotation,
            ..Transform::default()
        }
        .state(blocks, id)
    };
    Ok([
        transform(Mirror::LeftRight, Rotation::None)?,
        transform(Mirror::LeftRight, Rotation::Clockwise90)?,
        id,
        transform(Mirror::None, Rotation::Clockwise90)?,
    ])
}

impl Wood {
    fn load(blocks: &BlockRegistry, wood: &str) -> Result<Self, Error> {
        let name = format!("{wood}_fence");
        Ok(Self {
            log: default(blocks, &format!("{wood}_log"))?,
            planks: default(blocks, &format!("{wood}_planks"))?,
            fence: default(blocks, &name)?,
            left: oriented(blocks, &name, "west", "true")?,
            right: oriented(blocks, &name, "east", "true")?,
        })
    }
}

impl Palette {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let table = states::States::load(data, blocks)?;
        let mut materials = Vec::with_capacity(blocks.state_count());
        for value in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(value);
            let state = blocks.state(id).ok_or(Error::Field("state"))?;
            let name = state.name().trim_start_matches("minecraft:");
            let info = table.get(id)?;
            let support = classify(name, state, info);
            let mut flags = 0;
            if states::solid_render(name, info) {
                flags |= 1;
            }
            if falling(name) {
                flags |= 2;
            }
            if support & CENTER_DOWN != 0 {
                flags |= 4;
            }
            if info.has(states::DOWN) {
                flags |= 8;
            }
            if info.has(states::UP) {
                flags |= 16;
            }
            for i in 0..4 {
                if support & (STURDY << i) != 0 {
                    flags |= 32 << i;
                }
            }
            if info.has(states::LIQUID) {
                flags |= 512;
            }
            if info.has(states::AIR) {
                flags |= 1024;
            }
            materials.push(Material {
                default: info.default,
                flags,
                replaceable: info.has(states::AIR | states::LIQUID)
                    || matches!(name, "glow_lichen" | "seagrass" | "tall_seagrass"),
                mark: matches!(name, "oak_fence" | "dark_oak_fence" | "wall_torch"),
                dry: info.has(states::EMPTY),
            });
        }
        Ok(Self {
            oak: Wood::load(blocks, "oak")?,
            dark: Wood::load(blocks, "dark_oak")?,
            cave: default(blocks, "cave_air")?,
            air: default(blocks, "air")?,
            chain: default(blocks, "iron_chain")?,
            lava: default(blocks, "lava")?,
            spawner: default(blocks, "spawner")?,
            web: default(blocks, "cobweb")?,
            rail: oriented(blocks, "rail", "shape", "north_south")?,
            cross_rail: oriented(blocks, "rail", "shape", "east_west")?,
            torch_front: oriented(blocks, "wall_torch", "facing", "south")?,
            torch_back: oriented(blocks, "wall_torch", "facing", "north")?,
            materials: materials.into_boxed_slice(),
        })
    }

    pub(super) fn get(&self, id: StateId) -> Result<Material, Error> {
        self.materials
            .get(usize::from(id.get()))
            .copied()
            .ok_or_else(|| decoration::Error::UnknownState(id).into())
    }
}

fn falling(name: &str) -> bool {
    name.ends_with("_concrete_powder")
        || name.ends_with("_anvil")
        || matches!(
            name,
            "anvil" | "gravel" | "sand" | "red_sand" | "dragon_egg"
        )
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Material {
    pub default: StateId,
    pub flags: u16,
    pub replaceable: bool,
    pub mark: bool,
    pub dry: bool,
}

impl Material {
    pub(super) fn solid(self) -> bool {
        self.flags & 1 != 0
    }

    pub(super) fn chain_anchor(self) -> bool {
        self.flags & 6 == 4
    }

    pub(super) fn sturdy(self, side: usize) -> bool {
        self.flags & (8 << side) != 0
    }

    pub(super) fn liquid(self) -> bool {
        self.flags & 512 != 0
    }

    pub(super) fn air(self) -> bool {
        self.flags & 1024 != 0
    }
}
