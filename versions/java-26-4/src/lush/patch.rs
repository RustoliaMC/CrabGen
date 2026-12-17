//! Ground columns in X/Z order, then pool filling and nested vegetation
//! in Java position set order.

use super::order::order_positions;
use super::{Attempt, Error, OreWorld, Pos, Random, RandomSource, StateId, up};

#[derive(Debug, Clone, Copy)]
pub(super) enum Size {
    Fixed(i32),
    Uniform(i32, i32),
}

impl Size {
    fn sample(self, random: &mut Random) -> Result<i32, Error> {
        Ok(match self {
            Self::Fixed(v) => v,
            Self::Uniform(min, max) => min + random.next_int_bound(max - min + 1)?,
        })
    }
}

#[derive(Debug)]
pub(super) struct Patch {
    pub(super) pool: bool,
    pub(super) direction: i32,
    pub(super) radius: Size,
    pub(super) depth: Size,
    pub(super) range: i32,
    pub(super) edge: f32,
    pub(super) extra: f32,
    pub(super) vegetation: f32,
    pub(super) replaceable: u8,
    pub(super) material: StateId,
}

impl<W: OreWorld, F> Attempt<'_, W, F> {
    pub(super) fn patch<E: From<Error>>(&mut self, profile: &Patch, at: Pos) -> Result<bool, E>
    where
        F: FnMut(&mut W, &str, Pos, &mut Random) -> Result<bool, E>,
    {
        let mut terrain = self.ground(profile, at)?;
        if profile.pool {
            terrain = self.flood(terrain)?;
        }
        for &point in &terrain {
            if profile.vegetation <= 0.0 || self.random.next_float() >= profile.vegetation {
                continue;
            }
            let target = if profile.pool {
                point
            } else {
                up(point, -profile.direction)
            };
            if self.place_child(target)?
                && profile.pool
                && let Some(wet) = self.read(point)?.wet
            {
                self.write(point, wet)?;
            }
        }
        Ok(!terrain.is_empty())
    }

    fn ground(&mut self, profile: &Patch, [x, y, z]: Pos) -> Result<Vec<Pos>, Error> {
        let rx = profile.radius.sample(self.random)? + 1;
        let rz = profile.radius.sample(self.random)? + 1;
        let mut terrain = Vec::new();
        for dx in -rx..=rx {
            for dz in -rz..=rz {
                let edge_x = dx.abs() == rx;
                let edge_z = dz.abs() == rz;
                if edge_x && edge_z {
                    continue;
                }
                if (edge_x || edge_z)
                    && (profile.edge == 0.0 || self.random.next_float() > profile.edge)
                {
                    continue;
                }
                if let Some(point) = self.column(profile, [x + dx, y, z + dz])? {
                    terrain.push(point);
                }
            }
        }
        order_positions(&mut terrain);
        Ok(terrain)
    }

    fn column(&mut self, profile: &Patch, mut at: Pos) -> Result<Option<Pos>, Error> {
        // The two scans have independent ranges. Search first for ground
        // and then back out of the wall until the cursor reaches air.
        for _ in 0..profile.range {
            if !self.read(at)?.air() {
                break;
            }
            at[1] += profile.direction;
        }
        for _ in 0..profile.range {
            if self.read(at)?.air() {
                break;
            }
            at[1] -= profile.direction;
        }
        let surface = up(at, profile.direction);
        let face = u8::from(profile.direction < 0);
        if !self.read(at)?.air() || !self.read(surface)?.supports(face) {
            return Ok(None);
        }
        let depth = profile.depth.sample(self.random)?
            + i32::from(profile.extra > 0.0 && self.random.next_float() < profile.extra);
        let mut cursor = surface;
        for n in 0..depth {
            let block = self.read(cursor)?;
            // An existing patch block consumes a layer without moving.
            if block.info.default == profile.material {
                continue;
            }
            if !block.member(profile.replaceable) {
                return Ok((n > 0).then_some(surface));
            }
            self.write(cursor, profile.material)?;
            cursor[1] += profile.direction;
        }
        Ok(Some(surface))
    }

    fn flood(&mut self, terrain: Vec<Pos>) -> Result<Vec<Pos>, Error> {
        let mut pool = Vec::new();
        // Inspect all neighbors before replacing any ground with water.
        for at in terrain {
            if !self.exposed(at)? {
                pool.push(at);
            }
        }
        order_positions(&mut pool);
        for &point in &pool {
            self.write(point, self.palette.water)?;
        }
        Ok(pool)
    }

    fn exposed(&self, [x, y, z]: Pos) -> Result<bool, Error> {
        // Neighbor and its face towards the pool, in Java direction IDs.
        for (at, face) in [
            ([x, y, z - 1], 3),
            ([x + 1, y, z], 4),
            ([x, y, z + 1], 2),
            ([x - 1, y, z], 5),
            ([x, y - 1, z], 1),
        ] {
            if !self.read(at)?.supports(face) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
