//! Tree decorators run after foliage, before leaf distance propagation.

use super::{
    Attempt, BlockRegistry, Error, Pos, Random, RandomSource, StateId, TreeWorld, trunk::SIDES, up,
};
use crate::{
    decoration::HeightSource,
    feature_values::{Weighted, order_positions, replace, state},
    heightmaps::Kind,
};
use serde_json::Value;

#[derive(Debug)]
pub(super) enum Decorator {
    Propagules(super::mangrove::Propagules),
    Heart(f32, StateId),
    Moss(super::pale::Moss),
    Podzol(StateId),
    Shelves(f32),
    TrunkVines,
    LeafVines(f32),
    Cocoa {
        chance: f32,
        states: super::vines::Cocoa,
    },
    Nest {
        chance: f32,
        block: StateId,
    },
    Ground {
        tries: i32,
        radius: i32,
        height: i32,
        choices: Weighted<StateId>,
    },
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the stock decorator stores probabilities as floats"
)]
pub(super) fn chance(raw: &Value) -> Result<f32, Error> {
    raw.as_f64()
        .filter(|p| (0.0..=1.0).contains(p))
        .map(|p| p as f32)
        .ok_or(Error::Field("decorator probability"))
}

pub(super) fn probability(raw: &Value) -> Result<f32, Error> {
    chance(&raw["probability"])
}

pub(super) fn weighted(blocks: &BlockRegistry, raw: &Value) -> Result<Weighted<StateId>, Error> {
    if raw["type"] != "minecraft:weighted" {
        return Err(Error::Field("decorator provider"));
    }
    Weighted::parse(&raw["entries"], Error::Field, |entry| {
        Ok(state(blocks, entry)?)
    })
}

impl Decorator {
    pub(super) fn parse(
        data: &super::DataPack,
        blocks: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        let n = |key: &str, default: i32, max: i32| {
            let Some(value) = raw.get(key) else {
                return Ok(default);
            };
            value
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| (0..=max).contains(n))
                .ok_or(Error::Field("decorator dimensions"))
        };
        match raw["type"].as_str() {
            Some("minecraft:alter_ground")
                if raw["provider"] == "minecraft:podzol_beneath_tree" =>
            {
                let soil = data.worldgen("block_state_provider", "podzol_beneath_tree")?;
                let rule = &soil["rules"][0];
                if soil["type"] != "minecraft:rule_based"
                    || rule["if_true"]["type"] != "minecraft:matching_block_tag"
                    || rule["if_true"]["tag"] != "minecraft:beneath_tree_podzol_replaceable"
                    || rule["then"]["id"] != "minecraft:podzol"
                {
                    return Err(Error::Field("podzol provider"));
                }
                Ok(Self::Podzol(state(blocks, &rule["then"])?))
            }
            Some("minecraft:trunk_vine") => Ok(Self::TrunkVines),
            Some("minecraft:attached_to_leaves") => Ok(Self::Propagules(
                super::mangrove::Propagules::parse(data, blocks, raw)?,
            )),
            Some("minecraft:pale_moss") => Ok(Self::Moss(super::pale::Moss::parse(blocks, raw)?)),
            Some("minecraft:creaking_heart") => super::pale::heart(blocks, raw),
            Some("minecraft:shelf_mushroom") => Ok(Self::Shelves(probability(raw)?)),
            Some("minecraft:leave_vine") => Ok(Self::LeafVines(probability(raw)?)),
            Some("minecraft:cocoa") => Ok(Self::Cocoa {
                chance: probability(raw)?,
                states: super::vines::Cocoa::resolve(blocks)?,
            }),
            Some("minecraft:beehive") => {
                let id = blocks
                    .default_state("bee_nest")
                    .ok_or(Error::Field("bee nest"))?;
                Ok(Self::Nest {
                    chance: probability(raw)?,
                    block: replace(blocks, id, "facing", "south")?,
                })
            }
            Some("minecraft:place_on_ground") => Ok(Self::Ground {
                tries: n("tries", 128, 256)?,
                radius: n("radius", 2, 8)?,
                height: n("height", 1, 8)?,
                choices: weighted(blocks, &raw["block_state_provider"])?,
            }),
            _ => Err(Error::Field("decorator")),
        }
    }
}

pub(super) fn shuffle(rng: &mut Random, list: &mut [Pos]) -> Result<(), Error> {
    let count = i32::try_from(list.len()).map_err(|_| Error::Field("shuffle count"))?;
    for bound in (2..=count).rev() {
        let index = rng.next_int_bound(bound)?.cast_unsigned() as usize;
        list.swap((bound - 1).cast_unsigned() as usize, index);
    }
    Ok(())
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn decorate(&mut self, decorators: &[Decorator]) -> Result<(), Error> {
        // An older trunk may occupy every log position. Fresh leaves
        // still get their decorators and consume the placement stream.
        if decorators.is_empty() {
            return Ok(());
        }
        let mut logs = self.logs.clone();
        order_positions(&mut logs);
        logs.sort_by_key(|p| p[1]);
        for decorator in decorators {
            match decorator {
                Decorator::Propagules(profile) => self.propagules(profile)?,
                Decorator::Heart(chance, state) => self.heart(&logs, *chance, *state)?,
                Decorator::Moss(moss) => self.pale_moss(&logs, moss)?,
                Decorator::Podzol(id) => self.podzol(&logs, *id)?,
                Decorator::Shelves(chance) => self.shelves(&logs, *chance)?,
                Decorator::TrunkVines => self.vines(&logs, None)?,
                Decorator::LeafVines(chance) => self.leaf_vines(*chance)?,
                Decorator::Cocoa { chance, states } => {
                    if self.random.next_float() < *chance {
                        self.cocoa(&logs, states)?;
                    }
                }
                Decorator::Nest { chance, block } => {
                    // The nest tests for logs before drawing its chance.
                    // Cocoa consumes its chance even with an empty trunk.
                    if !logs.is_empty() && self.random.next_float() < *chance {
                        self.nest(&logs, *block)?;
                    }
                }
                Decorator::Ground {
                    tries,
                    radius,
                    height,
                    choices,
                } => {
                    self.ground(&logs, *tries, *radius, *height, choices)?;
                }
            }
        }
        Ok(())
    }

    fn nest(&mut self, logs: &[Pos], block: StateId) -> Result<(), Error> {
        let Some(([_, lo, _], [_, hi, _])) = logs.first().zip(logs.last()) else {
            return Ok(());
        };
        let level = if let Some(leaf) = self.foliage.iter().map(|p| p[1]).min() {
            (leaf - 1).max(lo + 1)
        } else {
            (lo + 1 + self.random.next_int_bound(3)?).min(*hi)
        };
        let mut candidates = Vec::new();
        for &[x, y, z] in logs {
            if y == level {
                // Nests face south. An approach from the north is blocked.
                for [dx, dz] in SIDES.into_iter().skip(1) {
                    candidates.push([x + dx, y, z + dz]);
                }
            }
        }
        shuffle(self.random, &mut candidates)?;
        for at in candidates {
            let [x, y, z] = at;
            if !self.read(at)?.air() || !self.read([x, y, z + 1])?.air() {
                continue;
            }
            self.extras.push(at);
            self.world.set_tree_block(at, block, 19)?;
            let n = 2 + self.random.next_int_bound(2)?.cast_unsigned() as usize;
            let mut occupants = [0; 3];
            for ticks in &mut occupants[..n] {
                *ticks = u16::try_from(self.random.next_int_bound(599)?)
                    .map_err(|_| Error::Field("nest time"))?;
            }
            self.world.bee_nest(at, &occupants[..n])?;
            break;
        }
        Ok(())
    }

    fn ground(
        &mut self,
        logs: &[Pos],
        tries: i32,
        radius: i32,
        height: i32,
        choices: &Weighted<StateId>,
    ) -> Result<(), Error> {
        let Some(&[x, y, z]) = logs.first() else {
            return Ok(());
        };
        let mut lo = [x - radius, y - height, z - radius];
        let mut hi = [x + radius, y + height, z + radius];
        for p in logs.iter().take_while(|p| p[1] == y) {
            for axis in [0, 2] {
                lo[axis] = lo[axis].min(p[axis] - radius);
                hi[axis] = hi[axis].max(p[axis] + radius);
            }
        }
        for _ in 0..tries {
            let mut pos = lo;
            for i in 0..3 {
                pos[i] += self.random.next_int_bound(hi[i] - lo[i] + 1)?;
            }
            let above = up(pos, 1);
            let state = self.read(above)?;
            if !(state.air() || state.info.default == self.rules.vine) || !self.read(pos)?.solid() {
                continue;
            }
            let source = HeightSource::Live(Kind::MotionBlockingNoLeaves);
            let level = self
                .world
                .height(source, [pos[0], pos[2]])
                .ok_or(Error::Read(pos))?;
            if level <= above[1] {
                let id = *choices.sample(self.random)?;
                self.extras.push(above);
                self.world.set_tree_block(above, id, 19)?;
            }
        }
        Ok(())
    }
}
