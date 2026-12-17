//! Shelf mushrooms on standing trunks or separated fallen logs.

use super::{
    Attempt, BlockRegistry, Error, Pos, RandomSource, StateId, TreeWorld, trunk::SIDES, up,
};
use crate::{decoration::states, feature_values::replace};

#[derive(Debug)]
pub(super) struct Shelves {
    base: StateId,
    faces: [[StateId; 2]; 4],
}

impl Shelves {
    pub(super) fn resolve(blocks: &BlockRegistry) -> Result<Self, Error> {
        let base = blocks
            .default_state("shelf_mushroom")
            .ok_or(Error::Field("shelf mushroom"))?;
        let mut faces = [[base; 2]; 4];
        for (variants, side) in faces.iter_mut().zip(["north", "east", "south", "west"]) {
            let state = replace(blocks, base, "facing", side)?;
            *variants = [
                replace(blocks, state, "age", "0")?,
                replace(blocks, state, "age", "1")?,
            ];
        }
        Ok(Self { base, faces })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn shelves(&mut self, logs: &[Pos], chance: f32) -> Result<(), Error> {
        if self.random.next_float() >= chance {
            return Ok(());
        }
        let Some((first, last)) = logs.first().zip(logs.last()) else {
            return Ok(());
        };
        let fallen = first[1] == last[1];
        let sides = if fallen {
            if first[0] == last[0] { [1, 3] } else { [0, 2] }
        } else {
            let start = self.random.next_int_bound(4)?.cast_unsigned() as usize;
            [start, (start + 1) % 4]
        };
        for &log in logs {
            let [x, y, z] = log;
            if !fallen && !(1..=4).contains(&(y - first[1])) {
                continue;
            }
            for side in sides {
                if self.random.next_float() > 0.25 {
                    continue;
                }
                let [dx, dz] = SIDES[side];
                let at = [x + dx, y, z + dz];
                if !self.shelf_space(at)? {
                    continue;
                }
                if fallen {
                    if self.near_shelf(at)? || self.near_shelf(log)? {
                        continue;
                    }
                } else if self.read(up(at, -1))?.info.default == self.rules.shelves.base {
                    continue;
                }
                let age = self.random.next_int_bound(2)?.cast_unsigned() as usize;
                self.extras.push(at);
                self.world
                    .set_tree_block(at, self.rules.shelves.faces[side][age], 19)?;
                if !fallen {
                    break;
                }
            }
        }
        Ok(())
    }

    fn near_shelf(&self, [x, y, z]: Pos) -> Result<bool, Error> {
        for [dx, dz] in SIDES {
            if self.read([x + dx, y, z + dz])?.info.default == self.rules.shelves.base {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn shelf_space(&self, at @ [x, y, z]: Pos) -> Result<bool, Error> {
        let info = self.read(at)?.info;
        if !info.has(states::REPLACEABLE) || info.default == self.rules.water {
            return Ok(false);
        }
        for [dx, dz] in SIDES {
            if self.read([x + dx, y, z + dz])?.info.default == self.rules.water {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
