//! Buried secondary room and archaeology selection.

use super::{Error, Pos, RandomSource, ScatteredWorld, Stage};
use crate::scattered_blocks::{Effect, loot_block};
use crabgen_worldgen::random::{LegacyRandom, PositionalRandom};

const LOOT: &str = "minecraft:archaeology/desert_pyramid";

impl<W: ScatteredWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn cellar(&mut self) -> Result<(), Error> {
        self.stairwell()?;
        self.borders()?;
        self.roof()?;
        self.floor_pattern()?;
        self.archaeology()
    }

    fn stairwell(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        let west = d.steps[3][self.frame.face];
        for i in 1..=3 {
            self.put([12 + i, -i, 17], west)?;
        }
        let loose = self.world.region_random().next_bool();
        let sand = self.table.sand;
        self.fill([12, 0, 17], [16, 0, 17], sand)?;
        self.put([14, -1, 17], sand)?;
        self.put([15, -1, 17], if loose { sand } else { d.stone })?;
        self.put([16, -1, 17], if loose { d.stone } else { sand })?;
        self.put([15, -2, 17], sand)?;
        self.put([16, -2, 17], d.stone)?;
        self.put([16, -3, 17], sand)
    }

    fn borders(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        // Only replace existing non-air cells along these walls.
        for (y, state) in [(-3, d.cut), (-2, d.carved), (-1, d.cut)] {
            for [x0, x1, z0, z1] in [
                [13, 13, 10, 15],
                [19, 19, 10, 15],
                [13, 19, 10, 11],
                [13, 19, 16, 16],
            ] {
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        let at = self.frame.at([x, y, z]);
                        if self.inside(at) && !self.read(at)?.1.air {
                            self.put([x, y, z], state)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn roof(&mut self) -> Result<(), Error> {
        for x in 14..=18 {
            for z in 11..=15 {
                // Even cells outside the current target consume a region draw.
                let state = if self.world.region_random().next_float() < 0.33 {
                    self.table.desert.stone
                } else {
                    self.table.sand
                };
                self.put([x, 0, z], state)?;
            }
        }
        Ok(())
    }

    fn floor_pattern(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        self.put([16, -4, 13], d.blue)?;
        for [dx, dz] in [
            [1, -1],
            [1, 1],
            [-1, -1],
            [-1, 1],
            [2, 0],
            [-2, 0],
            [0, 2],
            [0, -2],
        ] {
            self.put([16 + dx, -4, 13 + dz], d.orange)?;
        }
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            self.put([16 + 3 * dx, -4, 13 + 3 * dz], d.orange)?;
            if dz != 1 {
                self.put([16 + 4 * dx, -3, 13 + 4 * dz], d.cut)?;
                self.put([16 + 4 * dx, -2, 13 + 4 * dz], d.carved)?;
            }
        }
        Ok(())
    }

    fn archaeology(&mut self) -> Result<(), Error> {
        let factory = LegacyRandom::new(self.table.seed).fork_positional();
        let [rx, ry, rz] = self.frame.at([14, 0, 11]);
        let mut roof = factory.at(rx, ry, rz);
        let roof_at = self.frame.at([
            14 + roof.next_int_bound(5)?,
            0,
            11 + roof.next_int_bound(5)?,
        ]);
        self.brushable(roof_at)?;

        // Every clip contributes the same complete set of candidates. Rebuild
        // it in world Y,Z,X order, the order of a Java BlockPos sorted set.
        let mut sites = self.sites();
        let bounds = self.frame.bounds;
        let [x, y, z] =
            std::array::from_fn(|i| bounds.min[i] + (bounds.max[i] - bounds.min[i] + 1) / 2);
        let mut random = factory.at(x, y, z);
        for index in (1..sites.len()).rev() {
            let bound = i32::try_from(index + 1).map_err(|_| Error::Field("sand count"))?;
            let chosen = usize::try_from(random.next_int_bound(bound)?)
                .map_err(|_| Error::Field("sand index"))?;
            sites.swap(index, chosen);
        }
        let count = usize::try_from(5 + random.next_int_bound(3)?)
            .map_err(|_| Error::Field("sand count"))?;
        for (index, at) in sites.into_iter().enumerate() {
            if index < count {
                self.brushable(at)?;
            } else if self.inside(at) {
                self.world.set_block(at, self.table.sand)?;
            }
        }
        Ok(())
    }

    fn sites(&self) -> Vec<Pos> {
        let mut sites = Vec::with_capacity(83);
        for y in -3..=-1 {
            for x in 14..=18 {
                for z in 11..=15 {
                    sites.push(self.frame.at([x, y, z]));
                }
            }
            if y < -1 {
                for [x, z] in [[13, 13], [19, 13], [16, 10], [16, 16]] {
                    sites.push(self.frame.at([x, y, z]));
                }
            }
        }
        sites.sort_unstable_by_key(|&[x, y, z]| [y, z, x]);
        sites
    }

    fn brushable(&mut self, at: Pos) -> Result<(), Error> {
        if self.inside(at) {
            let state = self.table.desert.suspicious;
            self.world.set_block(at, state)?;
            (self.sink)(
                self.world,
                loot_block(at, state, LOOT, super::super::packed(at)),
            )?;
        }
        Ok(())
    }
}
