//! Library shelves, mezzanine, chandelier and loot.

use super::{Effect, Error, OreWorld, Piece};
use crabgen_worldgen::random::RandomSource;

const LOOT: &str = "minecraft:chests/stronghold_library";

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn library(&mut self, door: &str, tall: bool) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [4, 1, 0])?;
        for y in 1..=4 {
            for x in 2..=11 {
                for z in 1..=13 {
                    if self.random.next_float() <= 0.07 {
                        self.put([x, y, z], p.web)?;
                    }
                }
            }
        }
        for z in 1..=13 {
            let column = (z - 1) % 4 == 0;
            let wall = if column { p.planks } else { p.shelf };
            for x in [1, 12] {
                self.fill([x, 1, z], [x, 4, z], wall)?;
            }
            if column {
                self.put([2, 3, z], p.torch_e)?;
                self.put([11, 3, z], p.torch_w)?;
            }
            if tall {
                for x in [1, 12] {
                    self.fill([x, 6, z], [x, 9, z], wall)?;
                }
            }
        }
        for z in (3..12).step_by(2) {
            for x in [3, 6, 9] {
                self.fill([x, 1, z], [x + 1, 3, z], p.shelf)?;
            }
        }
        if tall {
            self.mezzanine()?;
            self.chandelier()?;
        }
        self.chest([3, 3, 5], LOOT)?;
        if tall {
            self.put([12, 9, 1], p.cave)?;
            self.chest([12, 8, 1], LOOT)?;
        }
        Ok(())
    }

    fn mezzanine(&mut self) -> Result<(), Error> {
        let p = self.palette;
        let fence = &p.fence;
        for x in [1, 10] {
            self.fill([x, 5, 1], [x + 2, 5, 13], p.planks)?;
        }
        for z in [1, 12] {
            self.fill([4, 5, z], [9, 5, z + 1], p.planks)?;
        }
        for at in [[9, 5, 11], [8, 5, 11], [9, 5, 10]] {
            self.put(at, p.planks)?;
        }
        self.fill([3, 6, 3], [3, 6, 11], fence.ns)?;
        self.fill([10, 6, 3], [10, 6, 9], fence.ns)?;
        self.fill([4, 6, 2], [9, 6, 2], fence.ew)?;
        self.fill([4, 6, 12], [7, 6, 12], fence.ew)?;
        self.put([3, 6, 2], fence.ne)?;
        self.put([3, 6, 12], fence.se)?;
        self.put([10, 6, 2], fence.nw)?;
        for i in 0..=2 {
            self.put([8 + i, 6, 12 - i], fence.sw)?;
            if i < 2 {
                self.put([8 + i, 6, 11 - i], fence.ne)?;
            }
        }
        self.fill([10, 1, 13], [10, 7, 13], p.ladder_s)
    }

    fn chandelier(&mut self) -> Result<(), Error> {
        let p = self.palette;
        let fence = &p.fence;
        for y in [9, 8] {
            self.put([6, y, 7], fence.e)?;
            self.put([7, y, 7], fence.w)?;
        }
        self.fill([6, 7, 7], [7, 7, 7], fence.all)?;
        for (x, z, id) in [
            (5, 7, fence.e),
            (8, 7, fence.w),
            (6, 6, fence.ne),
            (6, 8, fence.se),
            (7, 6, fence.nw),
            (7, 8, fence.sw),
        ] {
            self.put([x, 7, z], id)?;
        }
        for [x, z] in [[5, 7], [8, 7], [6, 6], [6, 8], [7, 6], [7, 8]] {
            self.put([x, 8, z], p.torch)?;
        }
        Ok(())
    }
}
