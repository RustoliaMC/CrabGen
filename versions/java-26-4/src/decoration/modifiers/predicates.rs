//! Block predicates and bounded vertical scans used in Overworld placement.

use super::{Error, HeightSource, PlacementContext, Traversal, Value, integer, states};
use crabgen_data::blocks::{BlockRegistry, StateId};

type Pos = [i32; 3];

fn vector(value: &Value) -> Result<Pos, Error> {
    let Some([x, y, z]) = value.as_array().map(Vec::as_slice) else {
        return Err(Error::Field("predicate vector"));
    };
    let position = [integer(x)?, integer(y)?, integer(z)?];
    if position.iter().any(|n| !(-16..=16).contains(n)) {
        return Err(Error::Field("predicate offset"));
    }
    Ok(position)
}

fn shifted([x, y, z]: Pos, [dx, dy, dz]: Pos) -> Pos {
    [x + dx, y + dy, z + dz]
}

fn key(value: &Value) -> Result<&str, Error> {
    value
        .as_str()
        .and_then(|s| s.strip_prefix("minecraft:"))
        .ok_or(Error::Field("predicate identifier"))
}

fn vertical(value: &Value) -> Result<i32, Error> {
    match value.as_str() {
        Some("up") => Ok(1),
        Some("down") => Ok(-1),
        _ => Err(Error::Field("scan direction")),
    }
}

#[derive(Debug)]
pub(super) struct Predicate {
    offset: Pos,
    kind: Test,
}

#[derive(Debug)]
enum Test {
    All(Vec<Predicate>),
    Any(Vec<Predicate>),
    Not(Box<Predicate>),
    Volume(Pos, Pos, Box<Predicate>),
    Below(HeightSource),
    Inside,
    Flag(u32),
    Block(StateId),
    Blocks(Vec<StateId>),
    Cactus,
    Cane(StateId),
    Support(u32),
}

impl Predicate {
    pub(super) fn parse(value: &Value, blocks: &BlockRegistry) -> Result<Self, Error> {
        Self::compile(value, blocks, 0)
    }

    fn compile(value: &Value, blocks: &BlockRegistry, depth: u8) -> Result<Self, Error> {
        if depth > 8 {
            return Err(Error::Field("predicate depth"));
        }
        let offset = value.get("offset").map_or(Ok([0; 3]), vector)?;
        let sub = |child| Self::compile(child, blocks, depth + 1);
        let list = || {
            value["predicates"]
                .as_array()
                .filter(|items| items.len() <= 8)
                .ok_or(Error::Field("predicate list"))?
                .iter()
                .map(sub)
                .collect::<Result<Vec<_>, Error>>()
        };
        let block = |name| {
            blocks
                .default_state(name)
                .ok_or(Error::Field("predicate block"))
        };
        let kind = match key(&value["type"])? {
            "all_of" => Test::All(list()?),
            "any_of" => Test::Any(list()?),
            "not" => Test::Not(Box::new(sub(&value["predicate"])?)),
            "volume_match" => {
                let min = vector(&value["min"])?;
                let max = vector(&value["max"])?;
                if min.into_iter().zip(max).any(|(a, b)| a > b || b - a > 4)
                    || value["match"]["type"] != "minecraft:not"
                {
                    return Err(Error::Field("predicate volume"));
                }
                Test::Volume(min, max, Box::new(sub(&value["match"])?))
            }
            "inside_world_bounds" => Test::Inside,
            "below_heightmap" => Test::Below(HeightSource::parse(&value["heightmap"])?),
            "matching_block_tag" => Test::Flag(states::tag_mask(key(&value["tag"])?)?),
            "matching_blocks" => match value["blocks"].as_array() {
                None => Test::Block(block(key(&value["blocks"])?)?),
                Some(items) if (1..=16).contains(&items.len()) => Test::Blocks(
                    items
                        .iter()
                        .map(|item| block(key(item)?))
                        .collect::<Result<_, _>>()?,
                ),
                _ => return Err(Error::Field("predicate blocks")),
            },
            "matching_fluids" => Test::Flag(match (key(&value["fluids"])?, value.get("state")) {
                ("water", None) => states::WATER,
                ("water", Some(state)) if state["source"] == "true" => states::WATER_SOURCE,
                ("empty", None) => states::EMPTY,
                _ => return Err(Error::Field("predicate fluid")),
            }),
            "has_sturdy_face" => Test::Flag(if vertical(&value["direction"])? == 1 {
                states::UP
            } else {
                states::DOWN
            }),
            "replaceable" => Test::Flag(states::REPLACEABLE),
            "solid" => Test::Flag(states::SOLID),
            "would_survive" => match key(&value["state"])? {
                "cactus" => Test::Cactus,
                "sugar_cane" => Test::Cane(block("sugar_cane")?),
                "firefly_bush" | "oak_sapling" | "birch_sapling" | "spruce_sapling"
                | "cherry_sapling" | "acacia_sapling" | "dark_oak_sapling" | "jungle_sapling"
                | "pale_oak_sapling" | "poplar_sapling" => Test::Support(states::VEGETATION),
                "mangrove_propagule" => Test::Support(states::MANGROVE),
                _ => return Err(Error::Field("survival block")),
            },
            _ => return Err(Error::Field("predicate type")),
        };
        Ok(Self { offset, kind })
    }

    pub(super) fn test(
        &self,
        state: &Traversal<'_, impl PlacementContext>,
        at: Pos,
    ) -> Result<bool, Error> {
        let at = shifted(at, self.offset);
        let [x, y, z] = at;
        let read = |pos: Pos| {
            let id = state.context.block(pos).ok_or(Error::MissingBlock(pos))?;
            state.full()?.states.get(id)
        };
        let neighbors = |level| {
            [
                [x, level, z - 1],
                [x + 1, level, z],
                [x, level, z + 1],
                [x - 1, level, z],
            ]
        };
        let below = [x, y - 1, z];
        Ok(match &self.kind {
            Test::All(list) => {
                for p in list {
                    if !p.test(state, at)? {
                        return Ok(false);
                    }
                }
                true
            }
            Test::Any(list) => {
                for p in list {
                    if p.test(state, at)? {
                        return Ok(true);
                    }
                }
                false
            }
            Test::Not(p) => !p.test(state, at)?,
            Test::Volume(min, max, p) => {
                for dx in min[0]..=max[0] {
                    for dz in min[2]..=max[2] {
                        for dy in min[1]..=max[1] {
                            if !p.test(state, [x + dx, y + dy, z + dz])? {
                                return Ok(false);
                            }
                        }
                    }
                }
                true
            }
            Test::Inside => (-64..=319).contains(&y),
            Test::Below(source) => y < state.height(*source, [x, z])?,
            Test::Block(id) => read(at)?.default == *id,
            Test::Blocks(ids) => ids.contains(&read(at)?.default),
            Test::Flag(flag) => read(at)?.has(*flag),
            Test::Support(tag) => read(below)?.has(*tag),
            Test::Cactus => {
                for pos in neighbors(y) {
                    if read(pos)?.has(states::SOLID | states::LAVA) {
                        return Ok(false);
                    }
                }
                read(below)?.has(states::CACTUS) && !read([x, y + 1, z])?.has(states::LIQUID)
            }
            Test::Cane(id) => {
                let support = read(below)?;
                if support.default == *id {
                    return Ok(true);
                }
                if support.has(states::CANE) {
                    for pos in neighbors(y - 1) {
                        if read(pos)?.has(states::WATER | states::ADJACENT_CANE) {
                            return Ok(true);
                        }
                    }
                }
                false
            }
        })
    }
}

#[derive(Debug)]
pub(super) struct Scan {
    target: Predicate,
    allowed: Option<Predicate>,
    step: i32,
    limit: i32,
}

impl Scan {
    pub(super) fn parse(value: &Value, blocks: &BlockRegistry) -> Result<Self, Error> {
        let limit = integer(&value["max_steps"])?;
        if !(1..=32).contains(&limit) {
            return Err(Error::Field("environment scan steps"));
        }
        Ok(Self {
            target: Predicate::parse(&value["target_condition"], blocks)?,
            allowed: value
                .get("allowed_search_condition")
                .map(|v| Predicate::parse(v, blocks))
                .transpose()?,
            step: vertical(&value["direction_of_search"])?,
            limit,
        })
    }

    pub(super) fn apply(
        &self,
        state: &Traversal<'_, impl PlacementContext>,
        at: &mut Pos,
    ) -> Result<bool, Error> {
        let allowed = |pos| {
            self.allowed
                .as_ref()
                .map_or(Ok(true), |check| check.test(state, pos))
        };
        if !allowed(*at)? {
            return Ok(false);
        }
        for _ in 0..self.limit {
            if self.target.test(state, *at)? {
                return Ok(true);
            }
            at[1] += self.step;
            if !(state.chain.min_y..=319).contains(&at[1]) {
                return Ok(false);
            }
            if !allowed(*at)? {
                break;
            }
        }
        // A solid can be the target reached immediately after leaving air.
        // Test that final position even when the travel budget was exhausted.
        self.target.test(state, *at)
    }
}
