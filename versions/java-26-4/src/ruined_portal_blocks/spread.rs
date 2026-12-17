//! Ruined portal spread, drips and vegetation on the decoration stream.

use super::{
    Error, Growth, HeightSource, Level, Materials, OreWorld, Portal, Pos, Random, RandomSource,
    StateId, decoration, states,
};

const CHANCE: [f32; 14] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
];
const STEPS: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

pub(super) struct Spread<'a, W, F> {
    world: &'a mut W,
    random: &'a mut Random,
    portal: Portal<'a>,
    blocks: &'a Materials,
    trace: F,
}

impl<'a, W: OreWorld, F: FnMut(u8, i32)> Spread<'a, W, F> {
    pub(super) fn apply(
        world: &'a mut W,
        random: &'a mut Random,
        portal: Portal<'a>,
        blocks: &'a Materials,
        trace: F,
    ) -> Result<(), Error> {
        let mut spread = Self {
            world,
            random,
            portal,
            blocks,
            trace,
        };
        spread.scatter()?;
        let bounds = portal.bounds;
        let [left, bottom, front] = bounds.min;
        let [right, top, back] = bounds.max;
        for x in left + 1..right {
            for z in front + 1..back {
                if spread.read([x, bottom, z])? == blocks.rock {
                    spread.drip([x, bottom - 1, z])?;
                }
            }
        }
        if !matches!(portal.growth, Growth::None) {
            for z in front..=back {
                for y in bottom..=top {
                    for x in left..=right {
                        spread.vines([x, y, z])?;
                        if matches!(portal.growth, Growth::Jungle) {
                            spread.leaves([x, y, z])?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn read(&self, at: Pos) -> Result<StateId, Error> {
        self.world
            .block(at)
            .ok_or_else(|| decoration::Error::MissingBlock(at).into())
    }

    fn float(&mut self) -> f32 {
        let value = self.random.next_float();
        (self.trace)(24, self.random.count());
        value
    }

    fn choice(&mut self, bound: i32) -> Result<i32, Error> {
        let value = self.random.next_int_bound(bound)?;
        (self.trace)(31, self.random.count());
        Ok(value)
    }

    fn scatter(&mut self) -> Result<(), Error> {
        let bounds = self.portal.bounds;
        let extent = |i: usize| bounds.max[i] - bounds.min[i] + 1;
        let skip = self.choice((8 - (extent(0) + extent(2)) / 4).max(1))?;
        let [cx, _, cz] = self.portal.center;
        let origin = bounds.min[1];
        let layer = if matches!(self.portal.level, Level::Ocean) {
            HeightSource::OceanFloorWg
        } else {
            HeightSource::WorldSurfaceWg
        };
        for x in cx - 13..=cx + 13 {
            for z in cz - 13..=cz + 13 {
                let radius = (x - cx).abs() + (z - cz).abs() + skip;
                let index = usize::try_from(radius).map_err(|_| Error::Field("radius"))?;
                let Some(&limit) = CHANCE.get(index) else {
                    continue;
                };
                let draw = self.random.next_double();
                (self.trace)(26, self.random.count());
                if draw >= f64::from(limit) {
                    continue;
                }
                let height = self
                    .world
                    .height(layer, [x, z])
                    .filter(|h| (-64..=320).contains(h))
                    .ok_or(decoration::Error::MissingHeight(layer, [x, z]))?
                    - 1;
                let y = if matches!(self.portal.level, Level::Buried | Level::Nether) {
                    origin.min(height)
                } else {
                    height
                };
                if y.abs_diff(origin) > 3 || !self.rock([x, y, z])? {
                    continue;
                }
                if matches!(self.portal.growth, Growth::Jungle) {
                    self.leaves([x, y, z])?;
                }
                self.drip([x, y - 1, z])?;
            }
        }
        Ok(())
    }

    fn rock(&mut self, at: Pos) -> Result<bool, Error> {
        let state = self
            .portal
            .resource
            .template
            .state_info(self.read(at)?)?
            .default;
        if state == self.blocks.air
            || (state == self.blocks.lava && !matches!(self.portal.level, Level::Nether))
            || state == self.blocks.obsidian
            || self.blocks.protected.contains(&state)
        {
            return Ok(false);
        }
        let rock = if !self.portal.cold && self.float() < 0.07 {
            self.blocks.magma
        } else {
            self.blocks.rock
        };
        self.world.set_block(at, rock)?;
        Ok(true)
    }

    fn drip(&mut self, mut at: Pos) -> Result<(), Error> {
        self.rock(at)?;
        for _ in 0..8 {
            if self.float() >= 0.5 {
                break;
            }
            at[1] -= 1;
            self.rock(at)?;
        }
        Ok(())
    }

    fn leaves(&mut self, [x, y, z]: Pos) -> Result<(), Error> {
        let above = [x, y + 1, z];
        if self.float() < 0.5
            && self.read([x, y, z])? == self.blocks.rock
            && self
                .portal
                .resource
                .template
                .state_info(self.read(above)?)?
                .has(states::AIR)
        {
            self.world.set_block(above, self.blocks.leaves)?;
        }
        Ok(())
    }

    fn vines(&mut self, [x, y, z]: Pos) -> Result<(), Error> {
        let state = self.read([x, y, z])?;
        let template = &self.portal.resource.template;
        let info = template.state_info(state)?;
        if info.has(states::AIR) || info.default == self.blocks.vine {
            return Ok(());
        }
        let side = usize::try_from(self.choice(4)?).map_err(|_| Error::Field("vine side"))?;
        let [dx, dz] = STEPS[side];
        let adjacent = [x + dx, y, z + dz];
        if template.state_info(self.read(adjacent)?)?.has(states::AIR)
            && self.blocks.supports(state, side)?
        {
            self.world
                .set_block(adjacent, self.blocks.vines[side ^ 2])?;
        }
        Ok(())
    }
}
