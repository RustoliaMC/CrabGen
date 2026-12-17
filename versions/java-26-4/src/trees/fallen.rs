//! Stumps, separated horizontal logs and their attached vines and mushrooms.

use super::{
    Attempt, BlockRegistry, Error, Logs, Pos, RandomSource, Size, StateId, TreeWorld,
    decorators::{probability, shuffle, weighted},
    trunk::{SIDES, direction},
    up,
};
use crate::{
    decoration::states,
    feature_values::{Weighted, replace, state},
};
use serde_json::Value;

#[derive(Debug)]
enum Mushrooms {
    Fixed(StateId),
    Weighted(Weighted<StateId>),
}

#[derive(Debug)]
pub(super) struct Fallen {
    logs: Logs,
    length: Size,
    vines: Option<[StateId; 4]>,
    chance: f32,
    mushrooms: Mushrooms,
    shelf_chance: Option<f32>,
}

impl Fallen {
    pub(super) fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let (log, shelf_chance) = match raw["log_decorators"].as_array().map(Vec::as_slice) {
            Some([log]) => (log, None),
            Some([log, second]) if second["type"] == "minecraft:shelf_mushroom" => {
                (log, Some(probability(second)?))
            }
            _ => return Err(Error::Field("log decorators")),
        };
        if log["type"] != "minecraft:attached_to_logs"
            || log["directions"]
                .as_array()
                .is_none_or(|d| d.as_slice() != ["up"])
        {
            return Err(Error::Field("attached log direction"));
        }
        let vines = match raw["stump_decorators"].as_array().map(Vec::as_slice) {
            Some([]) => None,
            Some([entry]) if entry["type"] == "minecraft:trunk_vine" => {
                let id = blocks.default_state("vine").ok_or(Error::Field("vine"))?;
                Some([
                    replace(blocks, id, "south", "true")?,
                    replace(blocks, id, "west", "true")?,
                    replace(blocks, id, "north", "true")?,
                    replace(blocks, id, "east", "true")?,
                ])
            }
            _ => return Err(Error::Field("stump decorators")),
        };
        Ok(Self {
            logs: Logs::resolve(blocks, state(blocks, &raw["trunk_provider"])?)?,
            length: Size::parse(&raw["log_length"])?,
            vines,
            chance: probability(log)?,
            mushrooms: if log["block_provider"]["type"] == "minecraft:weighted" {
                Mushrooms::Weighted(weighted(blocks, &log["block_provider"])?)
            } else {
                Mushrooms::Fixed(state(blocks, &log["block_provider"])?)
            },
            shelf_chance,
        })
    }
}

fn step([x, y, z]: Pos, [dx, dz]: [i32; 2], length: i32) -> Pos {
    [x + dx * length, y, z + dz * length]
}

impl<W: TreeWorld> Attempt<'_, W> {
    fn fallen_log(&mut self, at: Pos, id: StateId) -> Result<(), Error> {
        self.world.set_tree_block(at, id, 3)?;
        for dy in 1..=2 {
            let above = up(at, dy);
            if self.read(above)?.air() {
                break;
            }
            self.world.mark_postprocessing(above)?;
        }
        Ok(())
    }

    fn supported(&self, at: Pos) -> Result<bool, Error> {
        Ok(self.read(up(at, -1))?.info.has(states::UP))
    }

    fn log_path(&self, start: Pos, dir: [i32; 2], length: i32) -> Result<Vec<Pos>, Error> {
        let mut at = up(start, 1);
        for _ in 0..6 {
            if self.read(at)?.valid() && self.supported(at)? {
                break;
            }
            at = up(at, -1);
        }
        let mut positions = Vec::new();
        let mut gap = 0;
        for i in 0..length {
            let pos = step(at, dir, i);
            if !self.read(pos)?.valid() {
                return Ok(Vec::new());
            }
            gap = if self.supported(pos)? { 0 } else { gap + 1 };
            if gap > 2 {
                return Ok(Vec::new());
            }
            positions.push(pos);
        }
        Ok(positions)
    }

    pub(super) fn fallen(&mut self, tree: &Fallen, at: Pos) -> Result<bool, Error> {
        self.fallen_log(at, tree.logs.vertical())?;
        if let Some(vines) = tree.vines {
            for i in [3, 1, 0, 2] {
                let next = step(at, SIDES[i], 1);
                if self.random.next_int_bound(3)? > 0 && self.read(next)?.air() {
                    self.world.set_tree_block(next, vines[i], 19)?;
                }
            }
        }
        let dir = direction(self.random)?;
        let length = tree.length.sample(self.random)? - 2;
        let start = step(at, dir, 2 + self.random.next_int_bound(2)?);
        let mut positions = self.log_path(start, dir, length)?;
        if positions.is_empty() {
            // The stump remains. No horizontal log decorators run here.
            return Ok(true);
        }
        let state = tree.logs.axis(dir[0], dir[1]);
        for &pos in &positions {
            self.fallen_log(pos, state)?;
        }
        crate::feature_values::order_positions(&mut positions);
        let ordered = tree.shelf_chance.map(|chance| (chance, positions.clone()));
        shuffle(self.random, &mut positions)?;
        for log in positions {
            // The single-element direction list still takes a bounded draw.
            self.random.next_int_bound(1)?;
            let above = up(log, 1);
            if self.random.next_float() <= tree.chance && self.read(above)?.air() {
                let mushroom = match &tree.mushrooms {
                    Mushrooms::Fixed(id) => *id,
                    Mushrooms::Weighted(items) => *items.sample(self.random)?,
                };
                self.world.set_tree_block(above, mushroom, 19)?;
            }
        }
        if let Some((chance, logs)) = ordered {
            self.shelves(&logs, chance)?;
        }
        Ok(true)
    }
}
