//! Registry-specific directional states and live input predicates.

use super::{BlockRegistry, DataPack, Error, StateId};
use crate::{
    decoration::states,
    templates::{Mirror, Rotation, Transform},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Material(u8);

impl Material {
    pub(super) fn air(self) -> bool {
        self.0 & 1 != 0
    }
    pub(super) fn chest(self) -> bool {
        self.0 & 2 != 0
    }
    pub(super) fn solid(self) -> bool {
        self.0 & 4 != 0
    }
    pub(super) fn mark(self) -> bool {
        self.0 & 8 != 0
    }
}

pub(super) fn materials(data: &DataPack, blocks: &BlockRegistry) -> Result<Box<[Material]>, Error> {
    let states = states::States::load(data, blocks)?;
    let mut result = Vec::with_capacity(blocks.state_count());
    for value in (0..=u16::MAX).take(blocks.state_count()) {
        let id = StateId::new(value);
        let name = blocks
            .state(id)
            .ok_or(Error::Field("state"))?
            .name()
            .trim_start_matches("minecraft:");
        let info = states.get(id)?;
        let shape = matches!(
            name,
            "torch" | "wall_torch" | "oak_fence" | "ladder" | "iron_bars"
        );
        result.push(Material(
            u8::from(info.has(states::AIR))
                | (u8::from(name == "chest") << 1)
                | (u8::from(states::solid_render(name, info)) << 2)
                | (u8::from(shape) << 3),
        ));
    }
    Ok(result.into_boxed_slice())
}

#[derive(Debug)]
pub(super) struct Palette {
    pub cave: StateId,
    pub brick: StateId,
    pub cracked: StateId,
    pub mossy: StateId,
    pub infested: StateId,
    pub cobble: StateId,
    pub slab: StateId,
    pub double_slab: StateId,
    pub brick_slab: StateId,
    pub cobble_stairs: StateId,
    pub brick_stairs: StateId,
    pub oak_door: [StateId; 2],
    pub iron_door: [StateId; 2],
    pub prison_door: [StateId; 2],
    pub button_n: StateId,
    pub button_s: StateId,
    pub bars_e: StateId,
    pub bars_w: StateId,
    pub bars_ew: StateId,
    pub bars_ns: StateId,
    pub bars_nse: StateId,
    pub planks: StateId,
    pub web: StateId,
    pub shelf: StateId,
    pub torch: StateId,
    pub torch_n: StateId,
    pub torch_e: StateId,
    pub torch_s: StateId,
    pub torch_w: StateId,
    pub ladder_w: StateId,
    pub ladder_s: StateId,
    pub fence: Fence,
    pub water: StateId,
    pub lava: StateId,
    pub spawner: StateId,
    pub portal: StateId,
    pub frame: [[StateId; 2]; 4],
    pub chest: [StateId; 4],
}

#[derive(Debug)]
pub(super) struct Fence {
    pub e: StateId,
    pub w: StateId,
    pub ne: StateId,
    pub nw: StateId,
    pub se: StateId,
    pub sw: StateId,
    pub ns: StateId,
    pub ew: StateId,
    pub all: StateId,
}

struct Binder<'a> {
    registry: &'a BlockRegistry,
    transform: Transform,
}

impl Binder<'_> {
    fn state(&self, name: &str, changes: &[(&str, &str)]) -> Result<StateId, Error> {
        let base = self
            .registry
            .default_state(name)
            .ok_or(Error::Field("block"))?;
        let state = self.registry.state(base).ok_or(Error::Field("state"))?;
        let id = self.registry.state_id(
            name,
            state.properties().map(|(key, old)| {
                let value = changes
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map_or(old, |&(_, v)| v);
                (key, value)
            }),
        )?;
        Ok(self.transform.state(self.registry, id)?)
    }

    fn door(&self, name: &str, facing: &str) -> Result<[StateId; 2], Error> {
        let half = |part| self.state(name, &[("facing", facing), ("half", part)]);
        Ok([half("lower")?, half("upper")?])
    }

    fn frame(&self, facing: &str) -> Result<[StateId; 2], Error> {
        let state = |eye| self.state("end_portal_frame", &[("facing", facing), ("eye", eye)]);
        Ok([state("false")?, state("true")?])
    }

    fn joined(&self, name: &str, sides: &[&str]) -> Result<StateId, Error> {
        let props = sides.iter().map(|side| (*side, "true")).collect::<Vec<_>>();
        self.state(name, &props)
    }

    fn fences(&self) -> Result<Fence, Error> {
        let link = |sides: &[&str]| self.joined("oak_fence", sides);
        Ok(Fence {
            e: link(&["east"])?,
            w: link(&["west"])?,
            ne: link(&["north", "east"])?,
            nw: link(&["north", "west"])?,
            se: link(&["south", "east"])?,
            sw: link(&["south", "west"])?,
            ns: link(&["north", "south"])?,
            ew: link(&["east", "west"])?,
            all: link(&["north", "south", "east", "west"])?,
        })
    }
}

impl Palette {
    pub(super) fn load(registry: &BlockRegistry) -> Result<[Self; 4], Error> {
        let bind = |mirror, rotation| {
            let binder = Binder {
                registry,
                transform: Transform {
                    mirror,
                    rotation,
                    ..Transform::default()
                },
            };
            Self::oriented(&binder)
        };
        Ok([
            bind(Mirror::LeftRight, Rotation::None)?,
            bind(Mirror::LeftRight, Rotation::Clockwise90)?,
            bind(Mirror::None, Rotation::None)?,
            bind(Mirror::None, Rotation::Clockwise90)?,
        ])
    }

    fn oriented(b: &Binder<'_>) -> Result<Self, Error> {
        let plain = |name| b.state(name, &[]);
        let side = |name, facing| b.state(name, &[("facing", facing)]);
        let bars = |links: &[&str]| b.joined("iron_bars", links);
        // Chests are oriented directly in world coordinates.
        let chest = |facing| {
            Binder {
                registry: b.registry,
                transform: Transform::default(),
            }
            .state("chest", &[("facing", facing)])
        };
        Ok(Self {
            cave: plain("cave_air")?,
            brick: plain("stone_bricks")?,
            cracked: plain("cracked_stone_bricks")?,
            mossy: plain("mossy_stone_bricks")?,
            infested: plain("infested_stone_bricks")?,
            cobble: plain("cobblestone")?,
            slab: plain("smooth_stone_slab")?,
            double_slab: b.state("smooth_stone_slab", &[("type", "double")])?,
            brick_slab: plain("stone_brick_slab")?,
            cobble_stairs: side("cobblestone_stairs", "south")?,
            brick_stairs: side("stone_brick_stairs", "north")?,
            oak_door: b.door("oak_door", "north")?,
            iron_door: b.door("iron_door", "north")?,
            prison_door: b.door("iron_door", "west")?,
            button_n: side("stone_button", "north")?,
            button_s: side("stone_button", "south")?,
            bars_e: bars(&["east"])?,
            bars_w: bars(&["west"])?,
            bars_ew: bars(&["east", "west"])?,
            bars_ns: bars(&["north", "south"])?,
            bars_nse: bars(&["north", "south", "east"])?,
            planks: plain("oak_planks")?,
            web: plain("cobweb")?,
            shelf: plain("bookshelf")?,
            torch: plain("torch")?,
            torch_n: side("wall_torch", "north")?,
            torch_e: side("wall_torch", "east")?,
            torch_s: side("wall_torch", "south")?,
            torch_w: side("wall_torch", "west")?,
            ladder_w: side("ladder", "west")?,
            ladder_s: side("ladder", "south")?,
            fence: b.fences()?,
            water: plain("water")?,
            lava: plain("lava")?,
            spawner: plain("spawner")?,
            portal: plain("end_portal")?,
            frame: [
                b.frame("north")?,
                b.frame("south")?,
                b.frame("east")?,
                b.frame("west")?,
            ],
            chest: [
                chest("north")?,
                chest("east")?,
                chest("south")?,
                chest("west")?,
            ],
        })
    }
}
