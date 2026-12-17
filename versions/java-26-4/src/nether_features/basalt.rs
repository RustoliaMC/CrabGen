//! Basalt-delta disks, stepped clusters and hanging valley formations.

use super::{
    Error, Pos, RandomSource,
    catalog::{AIR, BARRIER, DELTA_PROTECTED, LAVA},
    place::{Pass, shift},
};

const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

impl Pass<'_, '_> {
    pub(super) fn delta(&mut self, at: Pos) -> Result<bool, Error> {
        let [dx, dz] = if self.random.next_double() < 0.9 {
            [self.draw(3)?, self.draw(3)?]
        } else {
            [0, 0]
        };
        let rim = dx != 0 && dz != 0;
        let rx = 3 + self.draw(5)?;
        let rz = 3 + self.draw(5)?;
        let mut changed = false;
        // Manhattan shells. Positive Z is visited before its mirror.
        for distance in 0..=rx.max(rz) {
            let width = distance.min(rx);
            for x in -width..=width {
                let z = distance - x.abs();
                if z > rz {
                    continue;
                }
                for step in [z, -z] {
                    let pos = shift(at, x, 0, step);
                    if self.clear(pos)? {
                        if rim {
                            self.write(pos, self.blocks.magma)?;
                            changed = true;
                        }
                        let target = shift(pos, dx, 0, dz);
                        if self.clear(target)? {
                            self.write(target, self.blocks.lava)?;
                            changed = true;
                        }
                    }
                    if z == 0 {
                        break;
                    }
                }
            }
        }
        Ok(changed)
    }

    fn clear(&self, at: Pos) -> Result<bool, Error> {
        if self.blocks.has(self.read(at)?, LAVA | DELTA_PROTECTED)
            || !self.air(shift(at, 0, 1, 0))?
            || self.air(shift(at, 0, -1, 0))?
        {
            return Ok(false);
        }
        for [x, z] in SIDES {
            if self.air(shift(at, x, 0, z))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn columns(&mut self, at: Pos, large: bool) -> Result<bool, Error> {
        let dense = self.draw(10)? < 9;
        if !self.can_place(at)? {
            return Ok(false);
        }
        let height = if large {
            5 + self.draw(6)?
        } else {
            1 + self.draw(4)?
        };
        let radius = height.min(if dense { 5 } else { 8 });
        let mut changed = false;
        for _ in 0..if dense { 50 } else { 15 } {
            let dx = self.draw(2 * radius + 1)? - radius;
            self.draw(1)?; // Random box chooses Y even at a fixed layer.
            let dz = self.draw(2 * radius + 1)? - radius;
            let h = height - dx.abs() - dz.abs();
            if h < 0 {
                continue;
            }
            let reach = if large { 2 + self.draw(2)? } else { 1 };
            changed |= self.cluster(shift(at, dx, 0, dz), h, reach)?;
        }
        Ok(changed)
    }

    fn replace(&self, at: Pos) -> Result<bool, Error> {
        let block = self.read(at)?;
        Ok(self.blocks.has(block, AIR)
            || ((0..=32).contains(&at[1]) && self.blocks.has(block, LAVA)))
    }

    fn can_place(&self, at: Pos) -> Result<bool, Error> {
        Ok(self.replace(at)?
            && !self
                .blocks
                .has(self.read(shift(at, 0, -1, 0))?, AIR | BARRIER))
    }

    fn start(&self, mut at: Pos, distance: i32) -> Result<Option<Pos>, Error> {
        if self.replace(at)? {
            for _ in 0..distance {
                if at[1] <= 1 {
                    break;
                }
                if self.can_place(at)? {
                    return Ok(Some(at));
                }
                at[1] -= 1;
            }
        } else {
            for _ in 0..distance {
                if at[1] > 255 {
                    break;
                }
                let block = self.read(at)?;
                if self.blocks.has(block, BARRIER) {
                    break;
                }
                if self.blocks.has(block, AIR) {
                    return Ok(Some(at));
                }
                at[1] += 1;
            }
        }
        Ok(None)
    }

    fn cluster(&mut self, at: Pos, height: i32, reach: i32) -> Result<bool, Error> {
        let mut placed = false;
        for z in -reach..=reach {
            for x in -reach..=reach {
                let distance = x.abs() + z.abs();
                let Some(mut target) = self.start(shift(at, x, 0, z), distance)? else {
                    continue;
                };
                for _ in 0..=height - distance / 2 {
                    if self.replace(target)? {
                        self.write(target, self.blocks.basalt)?;
                        placed = true;
                    } else if self.read(target)? != self.blocks.basalt {
                        break;
                    }
                    target[1] += 1;
                }
            }
        }
        Ok(placed)
    }

    pub(super) fn pillar(&mut self, at: Pos) -> Result<bool, Error> {
        let bottom = self.descend(at, 1.0)?;
        // The cap starts at the last written block. Its patch projects
        // from the block beneath it down onto support.
        for dx in -3_i32..=3 {
            for dz in -3_i32..=3 {
                if self.draw(10)? >= 10 - dx.abs() * dz.abs() {
                    continue;
                }
                let mut pos = shift(bottom, dx, -1, dz);
                for _ in 0..3 {
                    if !self.air(shift(pos, 0, -1, 0))? {
                        break;
                    }
                    pos[1] -= 1;
                }
                if !self.air(shift(pos, 0, -1, 0))? {
                    self.write(pos, self.blocks.basalt)?;
                }
            }
        }
        for [dx, dz] in SIDES {
            if self.random.next_float() < 0.5 {
                self.write(shift(bottom, dx, 0, dz), self.blocks.basalt)?;
            }
        }
        for [dx, dz] in SIDES {
            self.descend(shift(at, dx, 0, dz), 0.9)?;
        }
        Ok(true)
    }

    fn descend(&mut self, mut at: Pos, chance: f32) -> Result<Pos, Error> {
        while self.air(at)? && self.random.next_float() < chance && at[1] >= 0 {
            self.write(at, self.blocks.basalt)?;
            at[1] -= 1;
        }
        Ok(shift(at, 0, 1, 0))
    }
}
