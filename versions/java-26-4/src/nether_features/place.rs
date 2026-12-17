//! Configured terminals reuse the caller's live neighborhood and counted
//! random stream. A successful slot need not have changed any blocks.

use super::{
    Error, Features, Pos, Random, RandomSource, StateId, Window,
    catalog::{AIR, Catalog, Spring},
};
use crate::{
    decoration::PlacementContext,
    ores::{self, OreWorld},
};

pub(super) struct Pass<'a, 'w> {
    pub blocks: &'a Catalog,
    pub world: &'a mut Window<'w>,
    pub random: &'a mut Random,
}

impl Features<'_> {
    pub(super) fn place(
        &self,
        world: &mut Window<'_>,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if self.ores.supports(id) {
            return world.ore(id, at, random);
        }
        let blocks = &self.catalog;
        let mut pass = Pass {
            blocks,
            world,
            random,
        };
        if let Some(spring) = blocks.springs.get(id) {
            return pass.spring(at, spring);
        }
        if let Some(plant) = blocks.simple.get(id) {
            let (state, support) = plant.choose(pass.random)?;
            if support != 0 && !blocks.has(pass.read(shift(at, 0, -1, 0))?, support) {
                return Ok(false);
            }
            pass.write(at, state)?;
            return Ok(true);
        }
        match id {
            "minecraft:glowstone_extra" => pass.spread(at, false),
            "minecraft:basalt_blobs" => pass.blob(at, blocks.basalt),
            "minecraft:blackstone_blobs" => pass.blob(at, blocks.blackstone),
            "minecraft:delta" => pass.delta(at),
            "minecraft:small_basalt_columns" => pass.columns(at, false),
            "minecraft:large_basalt_columns" => pass.columns(at, true),
            "minecraft:basalt_pillar" => pass.pillar(at),
            "minecraft:crimson_fungus" => pass.fungus(at, true),
            "minecraft:warped_fungus" => pass.fungus(at, false),
            "minecraft:twisting_vines" => pass.vine(at, 1),
            "minecraft:weeping_vines" => pass.weeping(at),
            _ => Err(Error::Unsupported(id.to_owned())),
        }
    }
}

pub(super) fn shift([x, y, z]: Pos, dx: i32, dy: i32, dz: i32) -> Pos {
    [x + dx, y + dy, z + dz]
}

const SIDES: [Pos; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

impl Pass<'_, '_> {
    pub(super) fn read(&self, at: Pos) -> Result<StateId, Error> {
        self.world
            .block(at)
            .ok_or_else(|| ores::Error::Read(at).into())
    }
    pub(super) fn air(&self, at: Pos) -> Result<bool, Error> {
        Ok(self.blocks.has(self.read(at)?, AIR))
    }
    pub(super) fn write(&mut self, at: Pos, state: StateId) -> Result<(), Error> {
        if (0..256).contains(&at[1]) {
            self.world.set_block(at, state)?;
        }
        Ok(())
    }
    pub(super) fn draw(&mut self, bound: i32) -> Result<i32, Error> {
        Ok(self.random.next_int_bound(bound)?)
    }
    pub(super) fn triangle(&mut self, n: i32) -> Result<i32, Error> {
        Ok(self.draw(n + 1)? - self.draw(n + 1)?)
    }

    fn spring(&mut self, at: Pos, rule: &Spring) -> Result<bool, Error> {
        let current = self.read(at)?;
        if !rule.valid.contains(&self.read(shift(at, 0, 1, 0))?)
            || (rule.below && !rule.valid.contains(&self.read(shift(at, 0, -1, 0))?))
            || !(self.blocks.has(current, AIR) || rule.valid.contains(&current))
        {
            return Ok(false);
        }
        let mut rocks = 0;
        let mut holes = 0;
        for [dx, dy, dz] in SIDES {
            if dy > 0 {
                continue;
            }
            let id = self.read(shift(at, dx, dy, dz))?;
            rocks += u8::from(rule.valid.contains(&id));
            holes += u8::from(self.blocks.has(id, AIR));
        }
        if (rocks, holes) != (rule.rocks, rule.holes) {
            return Ok(false);
        }
        self.write(at, self.blocks.lava)?;
        self.world.schedule_lava(at)?;
        Ok(true)
    }

    fn blob(&mut self, [x, y, z]: Pos, state: StateId) -> Result<bool, Error> {
        let mut y = y.clamp(1, 255);
        while y > 1 && self.read([x, y, z])? != self.blocks.rock {
            y -= 1;
        }
        if y <= 1 {
            return Ok(false);
        }
        let ranges = [3 + self.draw(5)?, 3 + self.draw(5)?, 3 + self.draw(5)?];
        let [rx, ry, rz] = ranges;
        let radius = rx.max(ry).max(rz);
        let mut success = false;
        // Each voxel is visited at most once. The replacement has no effect
        // on other candidates or the random stream.
        for dx in -rx..=rx {
            let height = ry.min(radius - dx.abs());
            for dy in -height..=height {
                let span = rz.min(radius - dx.abs() - dy.abs());
                for dz in -span..=span {
                    let at = [x + dx, y + dy, z + dz];
                    if self.read(at)? == self.blocks.rock {
                        self.write(at, state)?;
                        success = true;
                    }
                }
            }
        }
        Ok(success)
    }

    fn spread(&mut self, at: Pos, wart: bool) -> Result<bool, Error> {
        let (block, count) = if wart {
            (self.blocks.forest[0].hat, 200)
        } else {
            (self.blocks.glowstone, 1500)
        };
        self.write(at, block)?;
        for _ in 0..count {
            let target = if wart {
                self.weeping_offset(at, 5)?
            } else {
                shift(
                    at,
                    self.triangle(7)?,
                    self.draw(12)? - 11,
                    self.triangle(7)?,
                )
            };
            if !self.air(target)? {
                continue;
            }
            let mut matches = 0;
            for [dx, dy, dz] in SIDES {
                let neighbor = self.read(shift(target, dx, dy, dz))?;
                if neighbor == block || (wart && neighbor == self.blocks.rock) {
                    matches += 1;
                    if matches >= 2 {
                        break;
                    }
                }
            }
            if matches == 1 {
                self.write(target, block)?;
            }
        }
        Ok(true)
    }

    fn weeping_offset(&mut self, at: Pos, n: i32) -> Result<Pos, Error> {
        Ok(shift(
            at,
            self.triangle(n)?,
            -4 + self.draw(5)? + self.draw(2)?,
            self.triangle(n)?,
        ))
    }

    fn weeping(&mut self, at: Pos) -> Result<bool, Error> {
        self.spread(at, true)?;
        for _ in 0..100 {
            let pos = self.weeping_offset(at, 7)?;
            if self.air(pos)? {
                let support = self.read(shift(pos, 0, 1, 0))?;
                if support == self.blocks.rock || support == self.blocks.forest[0].hat {
                    self.vine(pos, -1)?;
                }
            }
        }
        Ok(true)
    }

    fn vine(&mut self, at: Pos, dy: i32) -> Result<bool, Error> {
        let down = dy < 0;
        let vine = if down {
            &self.blocks.weeping
        } else {
            &self.blocks.twisting
        };
        let mut length = match self.draw(15)? {
            0..10 => self.draw(8)?,
            10..12 => 1 + self.draw(if down { 16 } else { 15 })?,
            _ => 0,
        } + i32::from(down)
            + 1;
        // The allowed-placement scan starts one cell beyond the origin.
        for step in 0..length {
            if !self.air(shift(at, 0, (step + 1) * dy, 0))? {
                length = step;
                break;
            }
        }
        for i in 0..length {
            let state = if i + 1 == length {
                vine.tips[self.draw(9)?.cast_unsigned() as usize]
            } else {
                vine.body
            };
            self.write(shift(at, 0, i * dy, 0), state)?;
        }
        Ok(true)
    }
}
