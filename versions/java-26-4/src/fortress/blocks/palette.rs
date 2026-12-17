//! Oriented Nether brick, fence and stair states plus live material predicates.

use super::{BlockRegistry, DataPack, Error, StateId};
use crate::{
    decoration::states,
    templates::{Mirror, Rotation, Transform},
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Material(u8);

impl Material {
    pub(super) fn replaceable(self) -> bool {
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

pub(super) fn materials(
    data: &DataPack,
    registry: &BlockRegistry,
) -> Result<Box<[Material]>, Error> {
    let states = states::States::load(data, registry)?;
    let mut flags = Vec::with_capacity(registry.state_count());
    for n in (0..=u16::MAX).take(registry.state_count()) {
        let id = StateId::new(n);
        let name = registry
            .state(id)
            .ok_or(Error::Field("block"))?
            .name()
            .trim_start_matches("minecraft:");
        let info = states.get(id)?;
        let replaceable = info.has(states::AIR | states::LIQUID)
            || matches!(name, "glow_lichen" | "seagrass" | "tall_seagrass");
        flags.push(Material(
            u8::from(replaceable)
                | (u8::from(name == "chest") << 1)
                | (u8::from(states::solid_render(name, info)) << 2)
                | (u8::from(name == "nether_brick_fence") << 3),
        ));
    }
    Ok(flags.into_boxed_slice())
}

#[derive(Debug)]
pub(super) struct Palette {
    pub brick: StateId,
    pub air: StateId,
    pub lava: StateId,
    pub spawner: StateId,
    pub wart: StateId,
    pub sand: StateId,
    pub step_n: StateId,
    pub step_s: StateId,
    pub step_e: StateId,
    pub step_w: StateId,
    pub fence: StateId,
    pub ns: StateId,
    pub ew: StateId,
    pub ne: StateId,
    pub nw: StateId,
    pub se: StateId,
    pub sw: StateId,
    pub e: StateId,
    pub w: StateId,
    pub nsw: StateId,
    pub nse: StateId,
    pub chest: [StateId; 4],
}

fn changed(registry: &BlockRegistry, name: &str, props: &[(&str, &str)]) -> Result<StateId, Error> {
    let id = registry.default_state(name).ok_or(Error::Field("block"))?;
    let state = registry.state(id).ok_or(Error::Field("state"))?;
    Ok(registry.state_id(
        name,
        state.properties().map(|(key, value)| {
            let replacement = props.iter().find_map(|&(k, v)| (key == k).then_some(v));
            (key, replacement.unwrap_or(value))
        }),
    )?)
}

impl Palette {
    pub(super) fn load(registry: &BlockRegistry) -> Result<[Self; 4], Error> {
        let bind = |mirror, rotation| {
            Self::oriented(
                registry,
                Transform {
                    mirror,
                    rotation,
                    ..Transform::default()
                },
            )
        };
        Ok([
            bind(Mirror::LeftRight, Rotation::None)?,
            bind(Mirror::LeftRight, Rotation::Clockwise90)?,
            bind(Mirror::None, Rotation::None)?,
            bind(Mirror::None, Rotation::Clockwise90)?,
        ])
    }

    fn oriented(registry: &BlockRegistry, t: Transform) -> Result<Self, Error> {
        let plain = |name| registry.default_state(name).ok_or(Error::Field("block"));
        let fence = |sides: &[&str]| -> Result<_, Error> {
            let props = sides.iter().map(|side| (*side, "true")).collect::<Vec<_>>();
            Ok(t.state(registry, changed(registry, "nether_brick_fence", &props)?)?)
        };
        let step = |direction| -> Result<_, Error> {
            Ok(t.state(
                registry,
                changed(registry, "nether_brick_stairs", &[("facing", direction)])?,
            )?)
        };
        let chest = |direction| changed(registry, "chest", &[("facing", direction)]);
        Ok(Self {
            brick: plain("nether_bricks")?,
            air: plain("air")?,
            lava: plain("lava")?,
            spawner: plain("spawner")?,
            wart: plain("nether_wart")?,
            sand: plain("soul_sand")?,
            step_n: step("north")?,
            step_s: step("south")?,
            step_e: step("east")?,
            step_w: step("west")?,
            fence: plain("nether_brick_fence")?,
            ns: fence(&["north", "south"])?,
            ew: fence(&["east", "west"])?,
            ne: fence(&["north", "east"])?,
            nw: fence(&["north", "west"])?,
            se: fence(&["south", "east"])?,
            sw: fence(&["south", "west"])?,
            e: fence(&["east"])?,
            w: fence(&["west"])?,
            nsw: fence(&["north", "south", "west"])?,
            nse: fence(&["north", "south", "east"])?,
            chest: [
                chest("north")?,
                chest("east")?,
                chest("south")?,
                chest("west")?,
            ],
        })
    }
}
