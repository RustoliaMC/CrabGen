//! Neighbor changes and waterlogging needed by shipwrecks and ocean ruins.

use super::{BlockRegistry, Effect, Error, OreWorld, Placement, Pos, StateId, states};
use crate::simple_blocks::support::{STURDY, faces::classify};

const SIDES: [&str; 4] = ["north", "east", "south", "west"];
const STEPS: [Pos; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

#[derive(Clone, Copy, Debug)]
struct Stair {
    facing: usize,
    top: bool,
    variants: [StateId; 5],
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Stair(Stair),
    Fence([[StateId; 2]; 4]),
    Gate(usize),
    Door { upper: bool, opposite: StateId },
    Falling,
    BubbleBase,
    Fixed,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Neighbor {
    shape: Shape,
    pub logged: Option<StateId>,
    support: u32,
}

impl Neighbor {
    fn waterloggable(name: &str) -> bool {
        matches!(
            name,
            "sulfur_spike"
                | "chest"
                | "trapped_chest"
                | "ladder"
                | "iron_bars"
                | "sea_pickle"
                | "campfire"
                | "lantern"
        ) || [
            "_stairs",
            "_fence",
            "_slab",
            "_trapdoor",
            "_wall",
            "_pane",
            "_leaves",
            "_wall_sign",
            "_copper_chest",
            "_copper_lantern",
            "_copper_golem_statue",
        ]
        .iter()
        .any(|s| name.ends_with(s))
    }

    pub(super) fn new(
        registry: &BlockRegistry,
        id: StateId,
        info: states::Info,
    ) -> Result<Self, Error> {
        let block = registry.state(id).ok_or(Error::Field("neighbor"))?;
        let name = block.name().trim_start_matches("minecraft:");
        let property = |key| {
            block
                .properties()
                .find_map(|(k, v)| (k == key).then_some(v))
        };
        let with =
            |key: &str, value: &str| crate::feature_values::replace(registry, id, key, value);
        let facing = || {
            SIDES
                .iter()
                .position(|&side| property("facing") == Some(side))
                .ok_or(Error::Field("facing"))
        };
        let logged = if property("waterlogged").is_some()
            && property("type") != Some("double")
            && Self::waterloggable(name)
        {
            let wet = with("waterlogged", "true")?;
            Some(if name == "campfire" {
                crate::feature_values::replace(registry, wet, "lit", "false")?
            } else {
                wet
            })
        } else {
            None
        };
        let shape = match name {
            "sand" | "red_sand" | "gravel" | "suspicious_gravel" | "suspicious_sand" => {
                Shape::Falling
            }
            "magma_block" | "soul_sand" => Shape::BubbleBase,
            _ if name.ends_with("_stairs") => Shape::Stair(Stair {
                facing: facing()?,
                top: property("half") == Some("top"),
                variants: [
                    with("shape", "straight")?,
                    with("shape", "inner_left")?,
                    with("shape", "inner_right")?,
                    with("shape", "outer_left")?,
                    with("shape", "outer_right")?,
                ],
            }),
            _ if name.ends_with("_fence") && name != "nether_brick_fence" => {
                let mut sides = [[id; 2]; 4];
                for (i, key) in SIDES.iter().enumerate() {
                    sides[i] = [with(key, "false")?, with(key, "true")?];
                }
                Shape::Fence(sides)
            }
            _ if name.ends_with("_fence_gate") => Shape::Gate(facing()?),
            _ if name.ends_with("_door") => {
                let upper = property("half") == Some("upper");
                Shape::Door {
                    upper,
                    opposite: with("half", if upper { "lower" } else { "upper" })?,
                }
            }
            _ => Shape::Fixed,
        };
        let support = if matches!(
            name,
            "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
        ) || name.ends_with("_leaves")
            || name.ends_with("shulker_box")
        {
            0
        } else {
            classify(name, block, info)
        };
        Ok(Self {
            shape,
            logged,
            support,
        })
    }

    fn attaches(self, side: usize) -> bool {
        match self.shape {
            Shape::Fence(_) => true,
            Shape::Gate(facing) => facing % 2 != side % 2,
            _ => self.support & (STURDY << side) != 0,
        }
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Placement<'_, W, F> {
    pub(super) fn marine_shape(
        &mut self,
        at: Pos,
        state: StateId,
        step: Pos,
        other: StateId,
    ) -> Result<StateId, Error> {
        let catalog = &self.template.catalog;
        let current = catalog.neighbor(state)?;
        let neighbor = catalog.neighbor(other)?;
        if current.logged == Some(state) {
            (self.sink)(
                self.world,
                Effect::FluidTick {
                    at,
                    state: catalog.water,
                    delay: 5,
                },
            )?;
        }
        let result = match current.shape {
            Shape::Stair(stair) if step[1] == 0 => self.stair(at, stair)?,
            Shape::Fence(variants) if step[1] == 0 => {
                let side = STEPS
                    .iter()
                    .position(|&p| p == step)
                    .ok_or(Error::Field("side"))?;
                variants[side][usize::from(neighbor.attaches(side ^ 2))]
            }
            Shape::Door { upper, .. } if step[1] == if upper { -1 } else { 1 } => {
                match neighbor.shape {
                    Shape::Door {
                        upper: other_upper,
                        opposite,
                    } if upper != other_upper => opposite,
                    _ => catalog.air,
                }
            }
            Shape::Door { upper: false, .. }
                if step[1] == -1 && !catalog.states.get(other)?.has(states::UP) =>
            {
                catalog.air
            }
            Shape::Falling => {
                let block = catalog.states.get(state)?.default;
                (self.sink)(
                    self.world,
                    Effect::BlockTick {
                        at,
                        state: block,
                        delay: 2,
                    },
                )?;
                state
            }
            _ if state == catalog.water
                && step[1] == -1
                && matches!(neighbor.shape, Shape::BubbleBase) =>
            {
                (self.sink)(
                    self.world,
                    Effect::BlockTick {
                        at,
                        state,
                        delay: 20,
                    },
                )?;
                state
            }
            _ => state,
        };
        Ok(result)
    }

    fn stair(&self, at: Pos, stair: Stair) -> Result<StateId, Error> {
        let shape = |dir: usize| -> Result<Shape, Error> {
            let adjacent = std::array::from_fn(|i| at[i] + STEPS[dir][i]);
            Ok(self.template.catalog.neighbor(self.read(adjacent)?)?.shape)
        };
        for (dir, turn, index) in [(stair.facing, 2, 3), (stair.facing ^ 2, 0, 1)] {
            if let Shape::Stair(adj) = shape(dir)?
                && adj.top == stair.top
                && adj.facing % 2 != stair.facing % 2
                && !matches!(shape(adj.facing^turn)?,Shape::Stair(s) if s.top==stair.top && s.facing==stair.facing)
            {
                return Ok(
                    stair.variants[index + usize::from((stair.facing + 3) % 4 != adj.facing)]
                );
            }
        }
        Ok(stair.variants[0])
    }
}
