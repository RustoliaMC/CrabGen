//! Root column search, parent-controlled dirt placement and hanging roots.

use super::{
    Attempt, Error, OreWorld, Pos, Random, RandomSource, StateId,
    states::{AZALEA, ROOT, TREE},
    up,
};
use crate::{
    decoration::{
        HeightSource,
        states::{SOLID, WATER},
    },
    heightmaps::Kind,
};

#[derive(Debug)]
pub(super) struct Root {
    pub(super) azalea: bool,
    pub(super) height: i32,
    pub(super) clearance: i32,
    pub(super) water: i32,
    pub(super) distance: i32,
    pub(super) deviation: i32,
    pub(super) radius: i32,
    pub(super) attempts: i32,
    pub(super) material: StateId,
    pub(super) hanging: StateId,
    pub(super) span: i32,
    pub(super) spread: i32,
    pub(super) tries: i32,
}

fn offset(random: &mut Random, radius: i32) -> Result<i32, Error> {
    Ok(random.next_int_bound(radius)? - random.next_int_bound(radius)?)
}

impl<W: OreWorld, F> Attempt<'_, W, F> {
    pub(super) fn roots<E: From<Error>>(&mut self, profile: &Root, at: Pos) -> Result<bool, E>
    where
        F: FnMut(&mut W, &str, Pos, &mut Random) -> Result<bool, E>,
    {
        if !self.read(at)?.air() {
            return Ok(false);
        }
        let column = [at[0], at[2]];
        for layer in 0..profile.height {
            let target = up(at, layer + 1);
            let source = HeightSource::Live(Kind::WorldSurface);
            let cap = self
                .world
                .height(source, column)
                .ok_or(Error::Height(column))?;
            if target[1] > cap {
                break;
            }
            if !self.allowed(profile, target)? || !self.clearance(profile, target)? {
                continue;
            }
            let below = self.read(up(target, -1))?.info;
            if below.default == self.palette.lava || !below.has(SOLID) {
                break;
            }
            if self.place_child(target)? {
                self.dirt(profile, at, layer)?;
                self.hanging(profile, at)?;
                break;
            }
        }
        // The parent succeeds for any air origin, even if no child grew.
        Ok(true)
    }

    fn allowed(&self, profile: &Root, at: Pos) -> Result<bool, Error> {
        let state = self.read(at)?;
        if profile.azalea {
            Ok((state.air() || state.member(TREE)) && self.read(up(at, -1))?.member(AZALEA))
        } else {
            Ok(state.air())
        }
    }

    fn clearance(&self, profile: &Root, [x, y, z]: Pos) -> Result<bool, Error> {
        for i in 1..=profile.clearance {
            let state = self.read([x, y + i, z])?;
            if !(state.air() || i < profile.water && state.info.has(WATER)) {
                return Ok(false);
            }
        }
        if profile.distance > 0 {
            let step = profile.distance;
            for (xx, zz) in [(x, z + step), (x - step, z), (x, z - step), (x + step, z)] {
                if self.read([xx, y - profile.deviation, zz])?.air()
                    || !self.read([xx, y + profile.deviation, zz])?.air()
                {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn dirt(&mut self, profile: &Root, [x, y, z]: Pos, layers: i32) -> Result<(), Error> {
        for level in y..y + layers {
            for _ in 0..profile.attempts {
                let at = [
                    x + offset(self.random, profile.radius)?,
                    level,
                    z + offset(self.random, profile.radius)?,
                ];
                if self.read(at)?.member(ROOT) {
                    self.write(at, profile.material)?;
                }
            }
        }
        Ok(())
    }

    fn hanging(&mut self, profile: &Root, [x, y, z]: Pos) -> Result<(), Error> {
        for _ in 0..profile.tries {
            let at = [
                x + offset(self.random, profile.spread)?,
                y + offset(self.random, profile.span)?,
                z + offset(self.random, profile.spread)?,
            ];
            if self.read(at)?.air() && self.read(up(at, 1))?.supports(0) {
                self.write(at, profile.hanging)?;
            }
        }
        Ok(())
    }
}
