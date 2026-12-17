//! Pale oak decorators use the same feature stream for the ground patch,
//! moss hangers and any creaking heart.

use super::{
    Attempt, BlockRegistry, Error, Pos, RandomSource, StateId, TreeWorld,
    decorators::{Decorator, chance, probability, shuffle},
    up,
};
use crate::feature_values::replace;
use serde_json::Value;

#[derive(Debug)]
pub(super) struct Moss {
    trunk: f32,
    leaves: f32,
    ground: f32,
    tip: StateId,
    stem: StateId,
}

impl Moss {
    pub(super) fn parse(blocks: &BlockRegistry, v: &Value) -> Result<Self, Error> {
        let moss = blocks
            .default_state("pale_hanging_moss")
            .ok_or(Error::Field("hanging moss"))?;
        Ok(Self {
            trunk: chance(&v["trunk_probability"])?,
            leaves: chance(&v["leaves_probability"])?,
            ground: chance(&v["ground_probability"])?,
            tip: replace(blocks, moss, "tip", "true")?,
            stem: replace(blocks, moss, "tip", "false")?,
        })
    }
}

pub(super) fn heart(blocks: &BlockRegistry, v: &Value) -> Result<Decorator, Error> {
    let base = blocks
        .default_state("creaking_heart")
        .ok_or(Error::Field("creaking heart"))?;
    let natural = replace(blocks, base, "natural", "true")?;
    let dormant = replace(blocks, natural, "creaking_heart_state", "dormant")?;
    Ok(Decorator::Heart(probability(v)?, dormant))
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn pale_moss(&mut self, logs: &[Pos], moss: &Moss) -> Result<(), Error> {
        let mut shuffled = logs.to_vec();
        shuffle(self.random, &mut shuffled)?;
        let Some(&base) = shuffled.iter().min_by_key(|p| p[1]) else {
            return Ok(());
        };
        if self.random.next_float() < moss.ground {
            self.world.pale_patch(up(base, 1), self.random)?;
        }
        self.hangers(logs, moss.trunk, moss)?;
        self.hangers(&self.ordered_leaves(), moss.leaves, moss)
    }

    fn hangers(&mut self, positions: &[Pos], chance: f32, moss: &Moss) -> Result<(), Error> {
        for &pos in positions {
            let mut at = up(pos, -1);
            if self.random.next_float() >= chance || !self.read(at)?.air() {
                continue;
            }
            loop {
                let below = [at[0], at[1].checked_sub(1).ok_or(Error::Origin(at))?, at[2]];
                let tip = !self.read(below)?.air() || self.random.next_float() < 0.5;
                self.extras.push(at);
                self.world
                    .set_tree_block(at, if tip { moss.tip } else { moss.stem }, 19)?;
                if tip {
                    break;
                }
                at = below;
            }
        }
        Ok(())
    }

    pub(super) fn heart(&mut self, logs: &[Pos], chance: f32, state: StateId) -> Result<(), Error> {
        if logs.is_empty() || self.random.next_float() >= chance {
            return Ok(());
        }
        let mut candidates = logs.to_vec();
        shuffle(self.random, &mut candidates)?;
        'candidate: for at @ [x, y, z] in candidates {
            for [dx, dy, dz] in super::shape::DIRECTIONS {
                if !self.read([x + dx, y + dy, z + dz])?.log() {
                    continue 'candidate;
                }
            }
            self.extras.push(at);
            self.world.set_tree_block(at, state, 19)?;
            break;
        }
        Ok(())
    }
}
