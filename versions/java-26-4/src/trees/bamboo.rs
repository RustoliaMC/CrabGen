//! The bamboo feature grows one shoot and optionally replaces a disc
//! of surface blocks with podzol. Both profiles share the same palette.

use super::{Attempt, BlockRegistry, DataPack, Error, Pos, RandomSource, StateId, TreeWorld, up};
use crate::{
    decoration::HeightSource,
    feature_values::replace,
    heightmaps::{self, Kind},
};

const SUPPORT: u8 = 1;
const PODZOL: u8 = 2;

#[derive(Debug)]
pub(super) struct Bamboo {
    base: StateId,
    cap: StateId,
    large: StateId,
    small: StateId,
    podzol: StateId,
    flags: Box<[u8]>,
}

impl Bamboo {
    pub(super) fn resolve(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let supports = heightmaps::tag(data, blocks, "supports_bamboo")?;
        let surfaces = heightmaps::tag(data, blocks, "beneath_bamboo_podzol_replaceable")?;
        let mut flags = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let state = blocks
                .state(StateId::new(n))
                .ok_or(Error::Field("bamboo substrate"))?;
            let support = if supports.contains(state.name()) {
                SUPPORT
            } else {
                0
            };
            let podzol = if surfaces.contains(state.name()) {
                PODZOL
            } else {
                0
            };
            flags.push(support | podzol);
        }
        let base = blocks.state_id("bamboo", [("age", "1"), ("leaves", "none"), ("stage", "0")])?;
        let large = replace(blocks, base, "leaves", "large")?;
        Ok(Self {
            base,
            large,
            cap: replace(blocks, large, "stage", "1")?,
            small: replace(blocks, base, "leaves", "small")?,
            podzol: blocks
                .default_state("podzol")
                .ok_or(Error::Field("podzol"))?,
            flags: flags.into_boxed_slice(),
        })
    }

    fn has(&self, id: StateId, flag: u8) -> Result<bool, Error> {
        let flags = self
            .flags
            .get(usize::from(id.get()))
            .ok_or(Error::Field("bamboo state"))?;
        Ok(flags & flag != 0)
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn bamboo(&mut self, at: Pos, chance: f32) -> Result<bool, Error> {
        if !self.read(at)?.air() {
            return Ok(false);
        }
        // The stock return value counts an empty origin even if its
        // substrate fails, in which case there are no draws or writes.
        let bamboo = &self.rules.bamboo;
        if !bamboo.has(self.read(up(at, -1))?.info.default, SUPPORT)? {
            return Ok(true);
        }
        let height = 5 + self.random.next_int_bound(12)?;
        if self.random.next_float() < chance {
            self.bamboo_ground(at)?;
        }
        let mut pos = at;
        for _ in 0..height {
            if !self.read(pos)?.air() {
                break;
            }
            self.world.set_tree_block(pos, bamboo.base, 2)?;
            pos = up(pos, 1);
        }
        // The cap is written at the first unfilled position, including
        // the obstacle that stopped the stalk when it reached three cells.
        if pos[1] - at[1] >= 3 {
            self.world.set_tree_block(pos, bamboo.cap, 2)?;
            self.world.set_tree_block(up(pos, -1), bamboo.large, 2)?;
            self.world.set_tree_block(up(pos, -2), bamboo.small, 2)?;
        }
        Ok(true)
    }

    fn bamboo_ground(&mut self, [x, y, z]: Pos) -> Result<(), Error> {
        let radius = 1 + self.random.next_int_bound(4)?;
        let bamboo = &self.rules.bamboo;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let source = HeightSource::Live(Kind::WorldSurface);
                let top = self
                    .world
                    .height(source, [x + dx, z + dz])
                    .and_then(|h| h.checked_sub(1))
                    .ok_or(Error::Read([x + dx, y, z + dz]))?;
                let at = [x + dx, top, z + dz];
                if bamboo.has(self.read(at)?.info.default, PODZOL)? {
                    self.world.set_tree_block(at, bamboo.podzol, 2)?;
                }
            }
        }
        Ok(())
    }
}
