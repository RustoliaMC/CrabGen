//! Vine states use five attachment properties. Changes below a vine do
//! not trigger its support check. Horizontal faces can hang from a vine
//! directly above even when the adjacent block is empty.

use super::{
    Attempt, BlockRegistry, Cell, Error, Pos, RandomSource, StateId, TreeWorld, trunk::SIDES, up,
};
use crate::feature_values::{order_positions, replace};
use crabgen_data::blocks::BlockState;
use std::collections::BTreeSet;

const UP: u8 = 1;
const NORTH: u8 = 2;
const SOUTH: u8 = 4;
const WEST: u8 = 8;
const EAST: u8 = 16;
const FACES: [(&str, u8); 5] = [
    ("up", UP),
    ("north", NORTH),
    ("south", SOUTH),
    ("west", WEST),
    ("east", EAST),
];

pub(super) fn mask(state: BlockState<'_>) -> u8 {
    FACES
        .into_iter()
        .filter(|(key, _)| state.properties().any(|pair| pair == (*key, "true")))
        .fold(0, |bits, (_, bit)| bits | bit)
}

#[derive(Debug)]
pub(super) struct Cocoa([[StateId; 3]; 4]);

impl Cocoa {
    pub(super) fn resolve(blocks: &BlockRegistry) -> Result<Self, Error> {
        let cocoa = blocks.default_state("cocoa").ok_or(Error::Field("cocoa"))?;
        let mut states = [[cocoa; 3]; 4];
        for (variants, side) in states.iter_mut().zip(["north", "east", "south", "west"]) {
            let facing = replace(blocks, cocoa, "facing", side)?;
            for (state, age) in variants.iter_mut().zip(["0", "1", "2"]) {
                *state = replace(blocks, facing, "age", age)?;
            }
        }
        Ok(Self(states))
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn cocoa(&mut self, logs: &[Pos], states: &Cocoa) -> Result<(), Error> {
        let Some(&[_, base, _]) = logs.first() else {
            return Ok(());
        };
        for &[x, y, z] in logs.iter().take_while(|at| at[1] <= base + 2) {
            for ([dx, dz], variants) in SIDES.into_iter().zip(&states.0) {
                let fruit = [x - dx, y, z - dz];
                if self.random.next_float() <= 0.25 && self.read(fruit)?.air() {
                    let age = self.random.next_int_bound(3)?.cast_unsigned() as usize;
                    self.extras.push(fruit);
                    self.world.set_tree_block(fruit, variants[age], 19)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn ordered_leaves(&self) -> Vec<Pos> {
        // The decorator sees unique leaves in stable height order, after
        // the original placement set has been traversed by hash bucket.
        let mut leaves = self.foliage.clone();
        let mut seen = BTreeSet::new();
        leaves.retain(|at| seen.insert(*at));
        order_positions(&mut leaves);
        leaves.sort_by_key(|p| p[1]);
        leaves
    }

    pub(super) fn leaf_vines(&mut self, chance: f32) -> Result<(), Error> {
        self.vines(&self.ordered_leaves(), Some(chance))
    }

    pub(super) fn vines(&mut self, bases: &[Pos], leaf_chance: Option<f32>) -> Result<(), Error> {
        let length = if leaf_chance.is_some() { 5 } else { 1 };
        for &[x, y, z] in bases {
            for (dx, dz, face) in [(-1, 0, EAST), (1, 0, WEST), (0, -1, SOUTH), (0, 1, NORTH)] {
                let start = match leaf_chance {
                    Some(chance) => self.random.next_float() < chance,
                    None => self.random.next_int_bound(3)? > 0,
                };
                if start {
                    let vine = self.rules.vines[usize::from(face)];
                    for dy in 0..length {
                        let at = [x + dx, y - dy, z + dz];
                        if !self.read(at)?.air() {
                            break;
                        }
                        self.extras.push(at);
                        self.world.set_tree_block(at, vine, 19)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn update_vine(&mut self, at: Pos, cell: Cell) -> Result<(), Error> {
        let [x, y, z] = at;
        let old = cell.vine_mask;
        let mut mask = old;
        if mask != 0 {
            let above = self.read(up(at, 1))?;
            // The stock upward check passes DOWN as the direction to
            // MultifaceBlock.canAttachTo, testing the top of the neighbor.
            if above.attachment & 2 == 0 {
                mask &= !UP;
            }
            for (face, pos, opposite) in [
                (NORTH, [x, y, z - 1], 8),
                (SOUTH, [x, y, z + 1], 4),
                (WEST, [x - 1, y, z], 32),
                (EAST, [x + 1, y, z], 16),
            ] {
                if mask & face != 0
                    && above.vine_mask & face == 0
                    && self.read(pos)?.attachment & opposite == 0
                {
                    mask &= !face;
                }
            }
        }
        if mask == 0 {
            self.world.set_tree_block(at, self.rules.air, 2)?;
        } else if old != mask {
            self.world
                .set_tree_block(at, self.rules.vines[usize::from(mask)], 2)?;
        }
        Ok(())
    }
}
