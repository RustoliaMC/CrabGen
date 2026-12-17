//! Floor and ceiling clusters with pools, independent end selection,
//! overlap resolution and optional joined tips.

use super::{Error, IceCaves, Material, OreWorld, Pos, Random, RandomSource, SIDES, Spikes};
use crate::ice_caves::{Cell, POINTED, STONE, column::cluster_height, local, narrow};

#[derive(Debug, Clone, Copy)]
struct Attempt {
    chance: f64,
    density: f32,
    wetness: f32,
    distance: i32,
    height: i32,
}

fn resolve_overlap(
    top: i32,
    bottom: i32,
    down: i32,
    up: i32,
    rng: &mut Random,
) -> Result<(i32, i32), Error> {
    if top - down > bottom + up {
        return Ok((down, up));
    }
    let first = (top - down).max(bottom + 1);
    let last = (bottom + up).min(top - 1);
    // The split may follow the final overlapping cell.
    let split = first + rng.next_int_bound(last + 2 - first)?;
    Ok((top - split, split - 1 - bottom))
}

impl Spikes {
    pub(in crate::ice_caves) fn cluster(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        at @ [x, y, z]: Pos,
        rng: &mut Random,
    ) -> Result<bool, Error> {
        if !rules.read(world, at)?.open() {
            return Ok(false);
        }
        let height = self.settings.height.draw(rng)?;
        let wetness = if self.pools {
            (0.1 + 0.3 * narrow(rng.next_gaussian())).clamp(0.1, 0.9)
        } else {
            0.0
        };
        let density = self.settings.density.draw(rng);
        let rx = self.radius.draw(rng)?;
        let rz = self.radius.draw(rng)?;
        for dx in -rx..=rx {
            for dz in -rz..=rz {
                let edge = (rx - dx.abs()).min(rz - dz.abs());
                let chance = f64::from(0.1 + 0.9 * (local(edge) / 3.0).min(1.0));
                let attempt = Attempt {
                    chance,
                    density,
                    wetness,
                    distance: dx.abs() + dz.abs(),
                    height,
                };
                self.pair(rules, world, [x + dx, y, z + dz], attempt, rng)?;
            }
        }
        Ok(true)
    }

    fn pool(
        &self,
        rules: &IceCaves,
        world: &impl OreWorld,
        pos @ [x, y, z]: Pos,
    ) -> Result<bool, Error> {
        let floor = rules.read(world, pos)?;
        if floor.material == Material::Water || floor.id == self.base || floor.has(POINTED) {
            return Ok(false);
        }
        let water = |cell: Cell| cell.wet && cell.material != Material::Lava;
        if water(rules.read(world, [x, y + 1, z])?) {
            return Ok(false);
        }
        let valid = |cell: Cell| cell.has(STONE) || water(cell);
        for [dx, dz] in SIDES {
            if !valid(rules.read(world, [x + dx, y, z + dz])?) {
                return Ok(false);
            }
        }
        Ok(valid(rules.read(world, [x, y - 1, z])?))
    }

    fn layer(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        [x, y, z]: Pos,
        step: i32,
        rng: &mut Random,
    ) -> Result<(), Error> {
        let count = self.settings.layer.draw(rng)?;
        for i in 0..count {
            if !self.replace(rules, world, [x, y + i * step, z])? {
                break;
            }
        }
        Ok(())
    }

    fn pair(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        at @ [x, _, z]: Pos,
        attempt: Attempt,
        rng: &mut Random,
    ) -> Result<(), Error> {
        let Some(column) = rules.scan(world, at, 12, Cell::open, |c| !c.open())? else {
            return Ok(());
        };
        let (mut floor, ceiling) = (column.floor, column.ceiling);
        if floor.is_none() && ceiling.is_none() {
            return Ok(());
        }
        if rng.next_float() < attempt.wetness
            && let Some(bottom) = floor
            && self.pool(rules, world, [x, bottom, z])?
        {
            IceCaves::write(world, [x, bottom, z], rules.water)?;
            floor = Some(bottom - 1);
        }
        let mut down = 0;
        let mut up = 0;
        if rng.next_double() < attempt.chance
            && let Some(top) = ceiling
            && rules.read(world, [x, top, z])?.material != Material::Lava
        {
            self.layer(rules, world, [x, top, z], 1, rng)?;
            let limit = floor.map_or(attempt.height, |bottom| attempt.height.min(top - bottom));
            down = cluster_height(rng, attempt.density, limit, attempt.distance);
        }
        if rng.next_double() < attempt.chance
            && let Some(bottom) = floor
            && rules.read(world, [x, bottom, z])?.material != Material::Lava
        {
            self.layer(rules, world, [x, bottom, z], -1, rng)?;
            up = if ceiling.is_some() {
                (down + rng.next_int_bound(3)? - 1).max(0)
            } else {
                cluster_height(rng, attempt.density, attempt.height, attempt.distance)
            };
        }
        if let (Some(top), Some(bottom)) = (ceiling, floor) {
            (down, up) = resolve_overlap(top, bottom, down, up, rng)?;
        }
        let available = |y: i32, step: i32, limit: i32| -> Result<i32, Error> {
            for i in 1..=limit {
                if !rules.read(world, [x, y + step * i, z])?.open() {
                    return Ok(i - 1);
                }
            }
            Ok(limit)
        };
        if let Some(top) = ceiling {
            down = available(top, -1, down)?;
        }
        if let Some(bottom) = floor {
            up = available(bottom, 1, up)?;
        }
        let merge = rng.next_bool()
            && down > 0
            && up > 0
            && ceiling
                .zip(floor)
                .is_some_and(|(top, bottom)| down + up == top - bottom - 1);
        if let Some(top) = ceiling {
            self.grow(rules, world, [x, top - 1, z], -1, down, merge)?;
        }
        if let Some(bottom) = floor {
            self.grow(rules, world, [x, bottom + 1, z], 1, up, merge)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_worldgen::random::Xoroshiro;

    #[test]
    fn meeting_points_preserve_the_open_span() {
        let mut rng = Random::new(Xoroshiro::new(-13));
        for height in 1..=11 {
            for down in 0..=height + 1 {
                for up in 0..=height + 1 {
                    let before = rng.count();
                    let pair = resolve_overlap(height - 6, -7, down, up, &mut rng).unwrap();
                    if down + up <= height {
                        assert_eq!(pair, (down, up));
                        assert_eq!(before, rng.count());
                    } else {
                        assert!(rng.count() > before);
                        assert!(pair.0 >= 0 && pair.1 >= 0);
                        assert_eq!(pair.0 + pair.1, height);
                    }
                }
            }
        }
    }
}
