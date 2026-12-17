//! Two-level junctions and the five crossing variants.

use super::{Compound, Effect, Error, OreWorld, Piece, flag};

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn five_way(&mut self, door: &str, tag: &Compound) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [4, 3, 0])?;
        for (field, x, y, z) in [
            ("leftLow", 0, 3, 1),
            ("rightLow", 9, 3, 1),
            ("leftHigh", 0, 5, 7),
            ("rightHigh", 9, 5, 7),
        ] {
            if flag(tag, field)? {
                self.fill([x, y, z], [x, y + 2, z + 2], p.cave)?;
            }
        }
        self.fill([5, 1, 10], [7, 3, 10], p.cave)?;
        self.bricks([1, 2, 1], [8, 2, 6], false)?;
        for x in [4, 8] {
            self.bricks([x, 1, 5], [x, 4, 9], false)?;
        }
        self.bricks([1, 4, 7], [3, 4, 9], false)?;
        self.bricks([1, 3, 5], [3, 3, 6], false)?;
        self.fill([1, 3, 4], [3, 3, 4], p.slab)?;
        self.fill([1, 4, 6], [3, 4, 6], p.slab)?;
        self.bricks([5, 1, 7], [7, 1, 8], false)?;
        self.fill([5, 1, 9], [7, 1, 9], p.slab)?;
        self.fill([5, 2, 7], [7, 2, 7], p.slab)?;
        for x in [4, 8] {
            self.fill([x, 5, 7], [x, 5, 9], p.slab)?;
        }
        self.fill([5, 5, 7], [7, 5, 9], p.double_slab)?;
        self.put([6, 5, 6], p.torch_s)
    }

    pub(super) fn crossing(&mut self, door: &str, variant: i32) -> Result<(), Error> {
        let p = self.palette;
        self.shell(door, [4, 1, 0])?;
        self.fill([4, 1, 10], [6, 3, 10], p.cave)?;
        for x in [0, 10] {
            self.fill([x, 1, 4], [x, 3, 6], p.cave)?;
        }
        match variant {
            0 => {
                self.fill([5, 1, 5], [5, 3, 5], p.brick)?;
                self.put([4, 3, 5], p.torch_w)?;
                self.put([6, 3, 5], p.torch_e)?;
                self.put([5, 3, 4], p.torch_s)?;
                self.put([5, 3, 6], p.torch_n)?;
                for x in [4, 6] {
                    self.fill([x, 1, 4], [x, 1, 6], p.slab)?;
                }
                for z in [4, 6] {
                    self.put([5, 1, z], p.slab)?;
                }
                Ok(())
            }
            1 => {
                for i in 3..=7 {
                    for at in [[3, 1, i], [7, 1, i], [i, 1, 3], [i, 1, 7]] {
                        self.put(at, p.brick)?;
                    }
                }
                self.fill([5, 1, 5], [5, 3, 5], p.brick)?;
                self.put([5, 4, 5], p.water)
            }
            2 => self.loft(),
            3 | 4 => Ok(()),
            _ => Err(Error::Field("Type")),
        }
    }

    fn loft(&mut self) -> Result<(), Error> {
        let p = self.palette;
        for i in 1..=9 {
            self.put([1, 3, i], p.cobble)?;
            self.put([9, 3, i], p.cobble)?;
        }
        for i in 1..=9 {
            self.put([i, 3, 1], p.cobble)?;
            self.put([i, 3, 9], p.cobble)?;
        }
        for y in [1, 3] {
            self.put([5, y, 4], p.cobble)?;
            self.put([5, y, 6], p.cobble)?;
        }
        for y in [1, 3] {
            self.put([4, y, 5], p.cobble)?;
            self.put([6, y, 5], p.cobble)?;
        }
        for y in 1..=3 {
            for z in [4, 6] {
                for x in [4, 6] {
                    self.put([x, y, z], p.cobble)?;
                }
            }
        }
        self.put([5, 3, 5], p.torch_n)?;
        for z in 2..=8 {
            for x in 2..=8 {
                if !(4..=6).contains(&z) || !(4..=6).contains(&x) {
                    self.put([x, 3, z], p.planks)?;
                }
            }
        }
        self.fill([9, 1, 3], [9, 3, 3], p.ladder_w)?;
        self.chest([3, 4, 8], "minecraft:chests/stronghold_crossing")
    }
}
