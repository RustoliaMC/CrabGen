//! Stairs, straight halls, turns, connectors, prisons and corridor chests.

use super::{Effect, Error, Key, OreWorld, Piece, Progress};
use crabgen_worldgen::random::RandomSource;

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn straight(&mut self, door: &str, left: bool, right: bool) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [1, 1, 0])?;
        self.fill([1, 1, 6], [3, 3, 6], p.cave)?;
        for z in [1, 5] {
            for (x, torch) in [(1, p.torch_e), (3, p.torch_w)] {
                if self.random.next_float() < 0.1 {
                    self.put([x, 2, z], torch)?;
                }
            }
        }
        for (open, x) in [(left, 0), (right, 4)] {
            if open {
                self.fill([x, 1, 2], [x, 3, 4], p.cave)?;
            }
        }
        Ok(())
    }

    pub(super) fn turn(&mut self, door: &str, left: bool) -> Result<(), Error> {
        self.shell(door, [1, 1, 0])?;
        let x = if left == (self.frame.direction >= 2) {
            0
        } else {
            4
        };
        self.fill([x, 1, 1], [x, 3, 3], self.palette.cave)
    }

    pub(super) fn filler(&mut self, steps: i32) -> Result<(), Error> {
        if !(1..=4).contains(&steps) {
            return Err(Error::Field("Steps"));
        }
        let p = self.palette;
        for z in 0..steps {
            for y in 0..=4 {
                for x in 0..=4 {
                    let edge = x == 0 || y == 0 || x == 4 || y == 4;
                    self.put([x, y, z], if edge { p.brick } else { p.cave })?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn corridor(
        &mut self,
        door: &str,
        placed: bool,
        progress: &mut Progress,
        key: Key,
    ) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [1, 1, 0])?;
        self.fill([1, 1, 6], [3, 3, 6], p.cave)?;
        self.fill([3, 1, 2], [3, 1, 4], p.brick)?;
        for at in [[3, 1, 1], [3, 1, 5], [3, 2, 2], [3, 2, 4]] {
            self.put(at, p.brick_slab)?;
        }
        self.fill([2, 1, 2], [2, 1, 4], p.brick_slab)?;
        let at = [3, 2, 3];
        if !placed && self.inside(self.frame.world(at)) && progress.visited.insert(key) {
            self.chest(at, "minecraft:chests/stronghold_corridor")?;
        }
        Ok(())
    }

    pub(super) fn prison(&mut self, door: &str) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [1, 1, 0])?;
        self.fill([1, 1, 10], [3, 3, 10], p.cave)?;
        for z in [1, 3, 7, 9] {
            self.bricks([4, 1, z], [4, 3, z], false)?;
        }
        for y in 1..=3 {
            self.put([4, y, 4], p.bars_ns)?;
            self.put([4, y, 5], p.bars_nse)?;
            self.put([4, y, 6], p.bars_ns)?;
            self.fill([5, y, 5], [7, y, 5], p.bars_ew)?;
        }
        for z in [2, 8] {
            self.put([4, 3, z], p.bars_ns)?;
        }
        let [lower, upper] = p.prison_door;
        for z in [2, 8] {
            self.put([4, 1, z], lower)?;
            self.put([4, 2, z], upper)?;
        }
        Ok(())
    }

    pub(super) fn stairs(&mut self, door: &str) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [1, 7, 0])?;
        self.fill([1, 1, 7], [3, 3, 7], p.cave)?;
        for z in 1..=6 {
            let y = 7 - z;
            self.fill([1, y, z], [3, y, z], p.cobble_stairs)?;
            if y > 1 {
                self.fill([1, y - 1, z], [3, y - 1, z], p.brick)?;
            }
        }
        Ok(())
    }

    pub(super) fn spiral(&mut self, door: &str) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [1, 7, 0])?;
        self.fill([1, 1, 4], [3, 3, 4], p.cave)?;
        // Each corner supports one slab. Straight sections drop a block
        // until the last half-step leading onto the floor.
        for (y, [x, z], [cx, cz]) in [
            (6, [2, 1], [1, 1]),
            (5, [1, 2], [1, 3]),
            (4, [2, 3], [3, 3]),
            (3, [3, 2], [3, 1]),
            (2, [2, 1], [1, 1]),
            (1, [1, 2], [1, 3]),
        ] {
            self.put([x, y, z], p.brick)?;
            if y > 1 {
                self.put([cx, y - 1, cz], p.brick)?;
            }
            self.put([cx, y, cz], p.slab)?;
        }
        Ok(())
    }
}
