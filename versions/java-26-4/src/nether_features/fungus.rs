//! Natural huge fungi. The stem may displace additional small plants.
//! Caps use a different replacement predicate, including in their hollow centers.

use super::{
    Error, Pos, RandomSource,
    catalog::{Forest, REPLACEABLE, STEM_REPLACEABLE},
    place::{Pass, shift},
};

impl Pass<'_, '_> {
    pub(super) fn fungus(&mut self, at: Pos, crimson: bool) -> Result<bool, Error> {
        let forest = &self.blocks.forest[usize::from(!crimson)];
        if self.read(shift(at, 0, -1, 0))? != forest.floor {
            return Ok(false);
        }
        let mut height = 4 + self.draw(10)?;
        if self.draw(12)? == 0 {
            height *= 2;
        }
        if at[1] + height + 1 >= 128 {
            return Ok(false);
        }
        let thick = self.random.next_float() < 0.06;
        self.write(at, self.blocks.air)?;
        self.stem(at, height, thick, forest)?;
        let cap = (self.draw(1 + height / 3)? + 5).min(height);
        let bottom = height - cap;
        for level in bottom..=height {
            let mut radius = if level < height - self.draw(3)? { 2 } else { 1 };
            if cap > 8 && level < bottom + 4 {
                radius = 3;
            }
            radius += i32::from(thick);
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let pos = shift(at, dx, level, dz);
                    if !self.blocks.has(self.read(pos)?, REPLACEABLE) {
                        continue;
                    }
                    let inner = dx.abs() != radius && dz.abs() != radius && level != height;
                    let corner = dx.abs() == radius && dz.abs() == radius;
                    if level < bottom + 3 {
                        if !inner {
                            self.skirt(pos, forest, crimson)?;
                        }
                    } else {
                        let chances = if inner {
                            [0.1, 0.2, 0.1]
                        } else if corner {
                            [0.01, 0.7, 0.083]
                        } else {
                            [0.0005, 0.98, 0.07]
                        };
                        self.cap_block(pos, forest, crimson, chances)?;
                    }
                }
            }
        }
        Ok(true)
    }

    fn stem(&mut self, at: Pos, height: i32, thick: bool, forest: &Forest) -> Result<(), Error> {
        let radius = i32::from(thick);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let corner = thick && dx.abs() == radius && dz.abs() == radius;
                for dy in 0..height {
                    let target = shift(at, dx, dy, dz);
                    if self
                        .blocks
                        .has(self.read(target)?, REPLACEABLE | STEM_REPLACEABLE)
                        && (!corner || self.random.next_float() < 0.1)
                    {
                        self.write(target, forest.stem)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn skirt(&mut self, at: Pos, forest: &Forest, crimson: bool) -> Result<(), Error> {
        if self.read(shift(at, 0, -1, 0))? == forest.hat {
            self.write(at, forest.hat)?;
        } else if f64::from(self.random.next_float()) < 0.15 {
            self.write(at, forest.hat)?;
            if crimson && self.draw(11)? == 0 {
                self.drape(at)?;
            }
        }
        Ok(())
    }

    fn cap_block(
        &mut self,
        at: Pos,
        forest: &Forest,
        crimson: bool,
        [decor, wart, vine]: [f32; 3],
    ) -> Result<(), Error> {
        if self.random.next_float() < decor {
            self.write(at, self.blocks.luminous)?;
        } else if self.random.next_float() < wart {
            self.write(at, forest.hat)?;
            // Warped fungi still consume the last draw with probability zero.
            if self.random.next_float() < vine && crimson {
                self.drape(at)?;
            }
        }
        Ok(())
    }

    fn drape(&mut self, at: Pos) -> Result<(), Error> {
        let mut pos = shift(at, 0, -1, 0);
        if !self.air(pos)? {
            return Ok(());
        }
        let mut length = 1 + self.draw(5)?;
        if self.draw(7)? == 0 {
            length *= 2;
        }
        for step in 0..=length {
            if self.air(pos)? {
                if step == length || !self.air(shift(pos, 0, -1, 0))? {
                    let age = self.draw(3)?.cast_unsigned() as usize;
                    self.write(pos, self.blocks.weeping.tips[6 + age])?;
                    break;
                }
                self.write(pos, self.blocks.weeping.body)?;
            }
            pos[1] -= 1;
        }
        Ok(())
    }
}
