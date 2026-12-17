//! Shared clipping, replacement and room, stair and crossing passes.

use super::{
    Bounds, Compound, Effect, Error, HeightSource, Material, OreWorld, Piece, Pos, StateId, Tag,
    decoration, frame,
};

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn inside(&self, at: Pos) -> bool {
        (0..3).all(|i| (self.clip.min[i]..=self.clip.max[i]).contains(&at[i]))
    }

    pub(super) fn read(&self, at: Pos) -> Result<Material, Error> {
        let id = self
            .world
            .block(at)
            .ok_or(decoration::Error::MissingBlock(at))?;
        self.rules.palette.get(id)
    }

    pub(super) fn get(&self, local: Pos) -> Result<Material, Error> {
        let at = self.frame.world(local);
        if self.inside(at) {
            self.read(at)
        } else {
            self.rules.palette.get(self.rules.palette.air)
        }
    }

    pub(super) fn interior(&self, [x, y, z]: Pos) -> Result<bool, Error> {
        let at = self.frame.world([x, y + 1, z]);
        if !self.inside(at) {
            return Ok(false);
        }
        let source = HeightSource::OceanFloorWg;
        let column = [at[0], at[2]];
        let height = self
            .world
            .height(source, column)
            .ok_or(decoration::Error::MissingHeight(source, column))?;
        Ok(at[1] < height)
    }

    pub(super) fn blocked(&self) -> Result<bool, Error> {
        let area = self.frame.area;
        let min: Pos = std::array::from_fn(|i| self.clip.min[i].max(area.min[i] - 1));
        let max: Pos = std::array::from_fn(|i| self.clip.max[i].min(area.max[i] + 1));
        let center = std::array::from_fn(|i| i32::midpoint(min[i], max[i]));
        let biome = self
            .world
            .biome(center)
            .ok_or(decoration::Error::MissingBiome(center))?;
        if self.rules.blocked.contains(biome) {
            return Ok(true);
        }
        // Check only the clipped outer shell. Liquid inside a dry shell
        // does not veto this piece.
        for [axis, a, b] in [[1, 0, 2], [2, 0, 1], [0, 2, 1]] {
            let mut at = min;
            for i in min[a]..=max[a] {
                at[a] = i;
                for j in min[b]..=max[b] {
                    at[b] = j;
                    for bound in [min[axis], max[axis]] {
                        at[axis] = bound;
                        if self.read(at)?.liquid() {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        Ok(false)
    }

    pub(super) fn place(&mut self, local: Pos, id: StateId) -> Result<(), Error> {
        let at = self.frame.world(local);
        if !self.inside(at) {
            return Ok(());
        }
        let palette = &self.rules.palette;
        let existing = self.read(at)?.default;
        if [
            self.wood.planks,
            self.wood.log,
            self.wood.fence,
            palette.chain,
        ]
        .contains(&existing)
        {
            return Ok(());
        }
        let state = palette.get(id)?;
        if !state.dry {
            return Err(Error::Field("wet output"));
        }
        self.world.set_block(at, id)?;
        if state.mark {
            (self.sink)(self.world, Effect::Mark(at))?;
        }
        Ok(())
    }

    pub(super) fn planks(&mut self, local: Pos) -> Result<(), Error> {
        let at = self.frame.world(local);
        if self.interior(local)? && !self.read(at)?.sturdy(1) {
            self.world.set_block(at, self.wood.planks)?;
        }
        Ok(())
    }

    fn fill(&mut self, min: Pos, max: Pos, id: StateId) -> Result<(), Error> {
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                for z in min[2]..=max[2] {
                    self.place([x, y, z], id)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn carve(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        self.fill(min, max, self.rules.palette.cave)
    }

    pub(super) fn room(&mut self, tag: &Compound) -> Result<(), Error> {
        let Bounds {
            min: [x, y, z],
            max: [x1, y1, z1],
        } = self.frame.area;
        self.carve([x, y + 1, z], [x1, (y + 3).min(y1), z1])?;
        let entrances = tag
            .get("Entrances")
            .and_then(Tag::as_list)
            .ok_or(Error::Field("Entrances"))?;
        for entry in entrances {
            let Bounds { mut min, max } = frame::bounds(entry)?;
            min[1] = max[1] - 2;
            self.carve(min, max)?;
        }
        self.dome([x, y + 4, z], [x1, y1, z1])
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "Java computes absolute dome centers and coordinates in single precision"
    )]
    fn dome(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        let width = (max[0] - min[0] + 1) as f32;
        let height = (max[1] - min[1] + 1) as f32;
        let length = (max[2] - min[2] + 1) as f32;
        let cx = min[0] as f32 + width / 2.0;
        let cz = min[2] as f32 + length / 2.0;
        for y in min[1]..=max[1] {
            let dy = (y - min[1]) as f32 / height;
            for x in min[0]..=max[0] {
                let dx = (x as f32 - cx) / (width * 0.5);
                for z in min[2]..=max[2] {
                    let dz = (z as f32 - cz) / (length * 0.5);
                    if dx * dx + dy * dy + dz * dz <= 1.05 {
                        self.place([x, y, z], self.rules.palette.cave)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn stairs(&mut self) -> Result<(), Error> {
        self.carve([0, 5, 0], [2, 7, 1])?;
        self.carve([0, 0, 7], [2, 2, 8])?;
        for i in 0..5 {
            self.carve([0, 5 - i - i32::from(i < 4), 2 + i], [2, 7 - i, 2 + i])?;
        }
        Ok(())
    }

    pub(super) fn crossing(&mut self, upper: bool) -> Result<(), Error> {
        let Bounds {
            min: [x, y, z],
            max: [x1, y1, z1],
        } = self.frame.area;
        self.cross(y, if upper { y + 2 } else { y1 })?;
        if upper {
            self.cross(y1 - 2, y1)?;
            self.carve([x + 1, y + 3, z + 1], [x1 - 1, y + 3, z1 - 1])?;
        }
        for i in [x + 1, x1 - 1] {
            for j in [z + 1, z1 - 1] {
                if !self.get([i, y1 + 1, j])?.air() {
                    self.fill([i, y, j], [i, y1, j], self.wood.planks)?;
                }
            }
        }
        for i in x..=x1 {
            for j in z..=z1 {
                self.planks([i, y - 1, j])?;
            }
        }
        Ok(())
    }

    fn cross(&mut self, lo: i32, hi: i32) -> Result<(), Error> {
        let Bounds {
            min: [x, _, z],
            max: [x1, _, z1],
        } = self.frame.area;
        self.carve([x + 1, lo, z], [x1 - 1, hi, z1])?;
        self.carve([x, lo, z + 1], [x1, hi, z1 - 1])
    }
}
