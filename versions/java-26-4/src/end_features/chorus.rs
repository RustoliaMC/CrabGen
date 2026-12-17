//! Depth-first chorus branching with live stem reconnection.
use super::{Error, Features, OreWorld, Pos, Random, RandomSource, Window};
use crate::decoration::PlacementContext;

const STEPS: [Pos; 6] = [
    [0, 0, -1],
    [1, 0, 0],
    [0, 0, 1],
    [-1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
];

fn step(at: Pos, side: usize) -> Pos {
    std::array::from_fn(|i| at[i] + STEPS[side][i])
}

impl Features<'_> {
    pub(super) fn chorus(
        &self,
        world: &mut Window<'_>,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if world.block(at) != Some(self.palette.air)
            || world.block(step(at, 4)) != Some(self.palette.stone)
        {
            return Ok(false);
        }
        self.stem(world, at)?;
        self.branch(world, random, at, at, 0)?;
        Ok(true)
    }

    fn clear(&self, world: &Window<'_>, at: Pos, except: Option<usize>) -> bool {
        (0..4).all(|side| {
            Some(side) == except || world.block(step(at, side)) == Some(self.palette.air)
        })
    }

    fn stem(&self, world: &mut Window<'_>, at: Pos) -> Result<(), Error> {
        let mut mask = 0;
        for side in 0..6 {
            let pos = step(at, side);
            let state = world.block(pos).ok_or(crate::ores::Error::Read(pos))?;
            if (side == 4 && state == self.palette.stone)
                || state == self.palette.flower
                || self.palette.stem.contains(&state)
            {
                mask |= 1 << side;
            }
        }
        world.set_block(at, self.palette.stem[mask])?;
        Ok(())
    }

    fn branch(
        &self,
        world: &mut Window<'_>,
        random: &mut Random,
        root: Pos,
        base: Pos,
        depth: u8,
    ) -> Result<(), Error> {
        let initial = i32::from(depth == 0);
        let height = random.next_int_bound(4)? + 1 + initial;
        let mut tip = base;
        for _ in 0..height {
            let above = step(tip, 5);
            if !self.clear(world, above, None) {
                return Ok(());
            }
            self.stem(world, above)?;
            self.stem(world, tip)?;
            tip = above;
        }
        let mut branched = false;
        if depth < 4 {
            let attempts = random.next_int_bound(4)? + initial;
            for _ in 0..attempts {
                let side = random.next_int_bound(4)?.cast_unsigned() as usize;
                let next = step(tip, side);
                if next[0].abs_diff(root[0]) >= 8
                    || next[2].abs_diff(root[2]) >= 8
                    || world.block(next) != Some(self.palette.air)
                    || world.block(step(next, 4)) != Some(self.palette.air)
                    || !self.clear(world, next, Some(side ^ 2))
                {
                    continue;
                }
                branched = true;
                self.stem(world, next)?;
                self.stem(world, tip)?;
                self.branch(world, random, root, next, depth + 1)?;
            }
        }
        if !branched {
            world.set_block(tip, self.palette.flower)?;
        }
        Ok(())
    }
}
