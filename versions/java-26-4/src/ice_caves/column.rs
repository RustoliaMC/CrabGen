//! Column scans for large and clustered speleothems. The starting block
//! must be open, then the first non-open block must qualify as an end.

use super::{
    Cell, Error, IceCaves, Material, OreWorld, Pos, Random, RandomSource, local, narrow, whole,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Column {
    pub(super) floor: Option<i32>,
    pub(super) ceiling: Option<i32>,
}

impl Column {
    pub(super) fn height(self) -> Option<i32> {
        Some(self.ceiling? - self.floor? - 1)
    }
}

impl IceCaves {
    pub(super) fn scan(
        &self,
        world: &impl OreWorld,
        at: Pos,
        range: i32,
        open: impl Fn(Cell) -> bool,
        accepts: impl Fn(Cell) -> bool,
    ) -> Result<Option<Column>, Error> {
        if !open(self.read(world, at)?) {
            return Ok(None);
        }
        let scan = |dy: i32| -> Result<Option<i32>, Error> {
            let mut pos = at;
            for _ in 1..range {
                pos[1] += dy;
                let cell = self.read(world, pos)?;
                if !open(cell) {
                    return Ok(accepts(cell).then_some(pos[1]));
                }
            }
            Ok(None)
        };
        Ok(Some(Column {
            ceiling: scan(1)?,
            floor: scan(-1)?,
        }))
    }

    pub(super) fn cluster(
        &self,
        world: &mut impl OreWorld,
        [x, y, z]: Pos,
        rng: &mut Random,
    ) -> Result<bool, Error> {
        if !self.read(world, [x, y, z])?.open() {
            return Ok(false);
        }
        let max_height = self.cluster.height.draw(rng)?;
        let density = self.cluster.density.draw(rng);
        // Both radii and the wetness provider are constants.
        for dx in -6_i32..=6 {
            for dz in -6_i32..=6 {
                let edge = 6 - dx.abs().max(dz.abs());
                let chance = 0.1 + 0.9 * (local(edge) / 3.0).min(1.0);
                let pos = [x + dx, y, z + dz];
                let Some(column) = self.scan(
                    world,
                    pos,
                    32,
                    |c| c.material == Material::Air,
                    |c| !c.open(),
                )?
                else {
                    continue;
                };
                let Some(ceiling) = column.ceiling else {
                    continue;
                };
                // Filtering to ceiling-only still consumes the wetness,
                // floor-chance and merge draws. The height bias uses the
                // original unfiltered column, including its floor.
                let _pool = rng.next_float();
                let start = [x + dx, ceiling, z + dz];
                let mut count = 0;
                if rng.next_double() < f64::from(chance)
                    && self.read(world, start)?.material != Material::Lava
                {
                    // The stock replacement set is empty, but its base layer
                    // thickness provider runs before that check.
                    let _thickness = self.cluster.layer.draw(rng)?;
                    let limit = max_height.min(column.height().unwrap_or(max_height));
                    count = cluster_height(rng, density, limit, dx.abs() + dz.abs());
                }
                let _floor = rng.next_double();
                let _merge = rng.next_bool();
                self.hang(world, start, count)?;
            }
        }
        Ok(true)
    }

    fn hang(
        &self,
        world: &mut impl OreWorld,
        [x, ceiling, z]: Pos,
        limit: i32,
    ) -> Result<(), Error> {
        if limit == 0 || self.read(world, [x, ceiling, z])?.id != self.packed {
            return Ok(());
        }
        let mut count = 0;
        while count < limit
            && self.read(world, [x, ceiling - count - 1, z])?.material == Material::Air
        {
            count += 1;
        }
        for i in 0..count {
            let thickness = match count - i {
                1 => 0,           // tip
                2 => 1,           // frustum
                _ if i == 0 => 3, // base
                _ => 2,           // middle
            };
            let state = self.points[usize::from(i == 0)][thickness];
            Self::write(world, [x, ceiling - i - 1, z], state)?;
        }
        Ok(())
    }
}

pub(super) fn cluster_height(random: &mut Random, density: f32, height: i32, distance: i32) -> i32 {
    if random.next_float() > density {
        return 0;
    }
    // The stock clamped normal provider narrows the Gaussian before
    // multiplying it by the deviation.
    let max = local(height);
    let mean = (max * 0.5) * (1.0 - (local(distance) / 8.0).min(1.0));
    let sample = mean + narrow(random.next_gaussian()) * 3.0;
    whole(f64::from(sample.clamp(0.0, max)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_worldgen::random::Xoroshiro;

    #[test]
    fn density_gate_precedes_the_normal_draw() {
        let mut rng = Random::new(Xoroshiro::new(12345));
        assert_eq!(cluster_height(&mut rng, 0.0, 5, 0), 0);
        assert_eq!(rng.count(), 1);
        let mut reference = rng.clone();
        let _density = reference.next_float();
        let value = 2.5 + 3.0 * narrow(reference.next_gaussian());
        let height = cluster_height(&mut rng, 1.0, 5, 0);
        assert_eq!(height, whole(f64::from(value.clamp(0.0, 5.0))));
        assert_eq!(rng.count(), reference.count());
        assert_eq!(rng.next_long(), reference.next_long());
    }
}
