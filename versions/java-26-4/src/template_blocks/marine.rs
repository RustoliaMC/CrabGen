//! Neighbor changes and waterlogging for marine templates and portals.

use super::{BlockRegistry, Effect, Error, OreWorld, Placement, Pos, StateId, states};
use crate::simple_blocks::support::{STURDY, faces::classify};

const SIDES: [&str; 4] = ["north", "east", "south", "west"];
const STEPS: [Pos; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

/// Wall states indexed by horizontal connection and tall-side masks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Wall {
    base: StateId,
    wet: bool,
    sides: u8,
    tall: u8,
    post: bool,
}

impl Wall {
    fn new<'a>(
        base: StateId,
        property: impl Fn(&'static str) -> Option<&'a str>,
    ) -> Result<Self, Error> {
        let mut wall = Self {
            base,
            wet: property("waterlogged") == Some("true"),
            sides: 0,
            tall: 0,
            post: property("up") == Some("true"),
        };
        for (side, key) in SIDES.into_iter().enumerate() {
            match property(key) {
                Some("none") => continue,
                Some("low") => {}
                Some("tall") => wall.tall |= 1 << side,
                _ => return Err(Error::Field("wall side")),
            }
            wall.sides |= 1 << side;
        }
        Ok(wall)
    }

    fn needs_post(self, cover: bool, upper: Option<Self>) -> bool {
        const NORTH_SOUTH: u8 = 0b0101;
        const EAST_WEST: u8 = 0b1010;
        if upper.is_some_and(|w| w.post) || !matches!(self.sides, NORTH_SOUTH | EAST_WEST | 0b1111)
        {
            return true;
        }
        if self.tall & NORTH_SOUTH == NORTH_SOUTH || self.tall & EAST_WEST == EAST_WEST {
            return false;
        }
        cover || upper.is_some()
    }
}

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
    Pane([[StateId; 2]; 4]),
    Wall(Wall),
    Gate(usize),
    Door { upper: bool, opposite: StateId },
    Falling,
    Log,
    Leaves(u8),
    Chest(Chest),
    Ladder(usize),
    WallBanner(usize),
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
    pub(super) fn wall(self) -> Option<Wall> {
        if let Shape::Wall(wall) = self.shape {
            Some(wall)
        } else {
            None
        }
    }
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
                | "soul_lantern"
                | "sculk_sensor"
                | "candle"
                | "white_candle"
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
        log: bool,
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
        let logged = if property("waterlogged").is_some()
            && property("type") != Some("double")
            && Self::waterloggable(name)
        {
            let wet = with("waterlogged", "true")?;
            Some(if matches!(name, "campfire" | "candle" | "white_candle") {
                crate::feature_values::replace(registry, wet, "lit", "false")?
            } else {
                wet
            })
        } else {
            None
        };
        let shape = if log {
            Shape::Log
        } else {
            Shape::new(name, registry, id, info.default, property)?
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

    fn supported(
        &self,
        step: Pos,
        neighbor: &Self,
        other: StateId,
        states: &states::States,
    ) -> Result<bool, Error> {
        match self.shape {
            Shape::Ladder(face) if step == STEPS[face ^ 2] => {
                Ok(neighbor.support & (STURDY << face) != 0)
            }
            // A wall banner can attach to a solid stair on a non-sturdy face.
            Shape::WallBanner(face) if step == STEPS[face ^ 2] => {
                Ok(states.get(other)?.has(states::SOLID))
            }
            _ => Ok(true),
        }
    }

    fn attaches(self, side: usize) -> bool {
        match self.shape {
            Shape::Fence(_) => true,
            Shape::Gate(facing) => facing % 2 != side % 2,
            _ => self.support & (STURDY << side) != 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Chest {
    base: StateId,
    facing: usize,
    half: usize,
    variants: [StateId; 3],
}

impl Chest {
    fn connected(self) -> usize {
        (self.facing + if self.half == 1 { 1 } else { 3 }) % 4
    }

    fn update(self, other: Shape, step: Pos) -> StateId {
        let Some(side) = STEPS.iter().position(|&dir| dir == step) else {
            return self.variants[self.half];
        };
        let mut half = self.half;
        if let Shape::Chest(adj) = other
            && adj.base == self.base
        {
            if half == 0
                && adj.half != 0
                && adj.facing == self.facing
                && adj.connected() == side ^ 2
            {
                half = 3 - adj.half;
            }
        } else if half != 0 && self.connected() == side {
            half = 0;
        }
        self.variants[half]
    }
}

impl Shape {
    fn tick_delay(self, neighbor: Self) -> Option<u32> {
        match self {
            Self::Falling => Some(2),
            Self::Leaves(distance) => {
                let other_distance = match neighbor {
                    Self::Log => 0,
                    Self::Leaves(adj) => adj,
                    _ => 7,
                };
                (distance != other_distance + 1).then_some(1)
            }
            _ => None,
        }
    }

    fn new<'a>(
        name: &str,
        registry: &BlockRegistry,
        id: StateId,
        base: StateId,
        property: impl Fn(&'static str) -> Option<&'a str>,
    ) -> Result<Self, Error> {
        let with =
            |key: &str, value: &str| crate::feature_values::replace(registry, id, key, value);
        let facing = || {
            SIDES
                .iter()
                .position(|&side| property("facing") == Some(side))
                .ok_or(Error::Field("facing"))
        };
        let shape = match name {
            "ladder" => Shape::Ladder(facing()?),
            "magenta_wall_banner" => Self::WallBanner(facing()?),
            "chest" | "trapped_chest" => Self::Chest(Chest {
                base,
                facing: facing()?,
                half: match property("type") {
                    Some("single") => 0,
                    Some("left") => 1,
                    Some("right") => 2,
                    _ => return Err(Error::Field("chest type")),
                },
                variants: [
                    with("type", "single")?,
                    with("type", "left")?,
                    with("type", "right")?,
                ],
            }),
            _ if name.ends_with("_leaves") => Self::Leaves(
                property("distance")
                    .and_then(|d| d.parse::<u8>().ok())
                    .filter(|d| (1..=7).contains(d))
                    .ok_or(Error::Field("leaf distance"))?,
            ),
            "anvil" | "damaged_anvil" | "chipped_anvil" | "sand" | "red_sand" | "gravel"
            | "suspicious_gravel" | "suspicious_sand" => Shape::Falling,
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
                Shape::Fence(connections(registry, id)?)
            }
            _ if name.ends_with("_pane") || name == "iron_bars" => {
                Shape::Pane(connections(registry, id)?)
            }
            _ if name.ends_with("_wall") => Shape::Wall(Wall::new(base, property)?),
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
        Ok(shape)
    }
}

fn connections(registry: &BlockRegistry, id: StateId) -> Result<[[StateId; 2]; 4], Error> {
    let mut result = [[id; 2]; 4];
    for (i, key) in SIDES.iter().enumerate() {
        let with = |value: &str| crate::feature_values::replace(registry, id, key, value);
        result[i] = [with("false")?, with("true")?];
    }
    Ok(result)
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
        if !current.supported(step, &neighbor, other, &catalog.states)? {
            return Ok(catalog.air);
        }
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
        if let Some(delay) = current.shape.tick_delay(neighbor.shape) {
            let block = catalog.states.get(state)?.default;
            (self.sink)(
                self.world,
                Effect::BlockTick {
                    at,
                    state: block,
                    delay,
                },
            )?;
        }
        let result = match current.shape {
            Shape::Stair(stair) if step[1] == 0 => self.stair(at, stair)?,
            Shape::Fence(variants) | Shape::Pane(variants) if step[1] == 0 => {
                let side = STEPS
                    .iter()
                    .position(|&p| p == step)
                    .ok_or(Error::Field("side"))?;
                let attach = if matches!(current.shape, Shape::Pane(_)) {
                    matches!(neighbor.shape, Shape::Pane(_) | Shape::Wall(_))
                        || neighbor.support & (STURDY << (side ^ 2)) != 0
                } else {
                    neighbor.attaches(side ^ 2)
                };
                variants[side][usize::from(attach)]
            }
            Shape::Wall(wall) if step[1] >= 0 => self.update_wall(at, wall, step, &neighbor)?,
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
            Shape::Chest(chest) => chest.update(neighbor.shape, step),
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

    fn update_wall(
        &self,
        [x, y, z]: Pos,
        mut wall: Wall,
        step: Pos,
        neighbor: &Neighbor,
    ) -> Result<StateId, Error> {
        if step[1] == 0 {
            let side = STEPS
                .iter()
                .position(|&d| d == step)
                .ok_or(Error::Field("wall side"))?;
            let connects = matches!(neighbor.shape, Shape::Pane(_) | Shape::Wall(_))
                || matches!(neighbor.shape,Shape::Gate(facing) if facing%2!=side%2)
                || neighbor.support & (STURDY << (side ^ 2)) != 0;
            if connects {
                wall.sides |= 1 << side;
            } else {
                wall.sides &= !(1 << side);
            }
        }
        let above = self.read([x, y + 1, z])?;
        let catalog = &self.template.catalog;
        let cover = catalog.states.get(above)?.has(states::DOWN);
        let upper = catalog.neighbor(above)?.wall();
        wall.tall = if cover {
            wall.sides
        } else {
            upper.map_or(0, |w| w.sides) & wall.sides
        };
        wall.post = wall.needs_post(cover, upper);
        catalog
            .walls
            .get(&wall)
            .copied()
            .ok_or(Error::Field("wall state"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_chests_split_and_rejoin_only_on_their_own_side() {
        let variants = [10, 11, 12].map(StateId::new);
        let left = Chest {
            base: variants[0],
            facing: 0,
            half: 1,
            variants,
        };
        let right = Chest { half: 2, ..left };
        let single = Chest { half: 0, ..left };
        assert_eq!(left.update(Shape::Fixed, STEPS[1]), variants[0]);
        assert_eq!(left.update(Shape::Fixed, STEPS[3]), variants[1]);
        assert_eq!(single.update(Shape::Chest(right), STEPS[1]), variants[1]);
        assert_eq!(single.update(Shape::Chest(right), STEPS[3]), variants[0]);
        assert_eq!(single.update(Shape::Chest(left), STEPS[3]), variants[2]);
    }

    #[test]
    fn settled_leaves_skip_redundant_ticks_only_at_the_expected_distance() {
        assert_eq!(Shape::Leaves(1).tick_delay(Shape::Log), None);
        assert_eq!(Shape::Leaves(2).tick_delay(Shape::Leaves(1)), None);
        assert_eq!(Shape::Leaves(7).tick_delay(Shape::Fixed), Some(1));
    }

    #[test]
    fn straight_walls_have_no_post_unless_supported_above() {
        let wall = Wall {
            base: StateId::new(0),
            wet: false,
            sides: 0b0101,
            tall: 0,
            post: false,
        };
        assert!(!wall.needs_post(false, None));
        assert!(wall.needs_post(true, None));
        let tall = Wall {
            tall: wall.sides,
            ..wall
        };
        assert!(!tall.needs_post(true, None));
        assert!(tall.needs_post(true, Some(Wall { post: true, ..wall })));
        let corner = Wall {
            sides: 0b0110,
            ..wall
        };
        assert!(corner.needs_post(false, None));
    }
}
