//! Stepped sandstone pyramid, twin gatehouses and trapped vault.

mod cellar;

use super::{
    BlockRegistry, Compound, Error, HeightSource, OreWorld, Pos, RandomSource, ScatteredWorld,
    Stage, StateId, Tag, building::oriented, feature_values,
};
use crate::heightmaps;

#[derive(Debug)]
pub(super) struct Desert {
    air: StateId,
    stone: StateId,
    cut: StateId,
    carved: StateId,
    orange: StateId,
    blue: StateId,
    slab: StateId,
    steps: [[StateId; 4]; 4],
    plate: StateId,
    tnt: StateId,
    pub(super) suspicious: StateId,
}

impl Desert {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let get = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let stairs = get("sandstone_stairs")?;
        let face = |v| {
            oriented(
                blocks,
                feature_values::replace(blocks, stairs, "facing", v)?,
            )
        };
        Ok(Self {
            air: get("air")?,
            stone: get("sandstone")?,
            cut: get("cut_sandstone")?,
            carved: get("chiseled_sandstone")?,
            orange: get("orange_terracotta")?,
            blue: get("blue_terracotta")?,
            slab: get("sandstone_slab")?,
            steps: [face("north")?, face("south")?, face("east")?, face("west")?],
            plate: get("stone_pressure_plate")?,
            tnt: get("tnt")?,
            suspicious: get("suspicious_sand")?,
        })
    }
}

impl<W: ScatteredWorld, F: FnMut(&mut W, super::Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn pyramid(&mut self, piece: &mut Compound) -> Result<(), Error> {
        if piece.get("id").and_then(Tag::as_str) != Some("minecraft:tedp") {
            return Err(Error::Field("desert pyramid"));
        }
        // The offset draw happens even on later clips, after ground alignment.
        let offset = -self.random.next_int_bound(3)?;
        if piece
            .get("HPos")
            .and_then(Tag::as_int)
            .ok_or(Error::Field("HPos"))?
            < 0
        {
            let bounds = self.frame.bounds;
            let mut low = 320;
            for z in bounds.min[2]..=bounds.max[2] {
                for x in bounds.min[0]..=bounds.max[0] {
                    low = low.min(self.height(
                        HeightSource::Live(heightmaps::Kind::MotionBlockingNoLeaves),
                        [x, z],
                    )?);
                }
            }
            self.move_ground(piece, low, offset);
        }
        let d = &self.table.desert;
        self.fill([0, -4, 0], [20, 0, 20], d.stone)?;
        for y in 1..=9 {
            self.fill([y, y, y], [20 - y, y, 20 - y], d.stone)?;
            self.fill([y + 1, y, y + 1], [19 - y, y, 19 - y], d.air)?;
        }
        for x in 0..=20 {
            for z in 0..=20 {
                self.column([x, -5, z], d.stone)?;
            }
        }
        self.gatehouses()?;
        self.galleries()?;
        self.mosaics()?;
        self.vault(piece)?;
        self.cellar()
    }
}

impl<W: OreWorld, F: FnMut(&mut W, super::Effect) -> Result<(), Error>> Stage<'_, W, F> {
    fn shell(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        let d = &self.table.desert;
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                for z in min[2]..=max[2] {
                    let at = [x, y, z];
                    let edge = (0..3).any(|i| at[i] == min[i] || at[i] == max[i]);
                    self.put(at, if edge { d.stone } else { d.air })?;
                }
            }
        }
        Ok(())
    }

    fn gatehouses(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        let [north, south, east, west] = d.steps.map(|states| states[self.frame.face]);
        for x in [2, 18] {
            self.shell([x - 2, 0, 0], [x + 2, 9, 4])?;
            self.fill([x - 1, 10, 1], [x + 1, 10, 3], d.stone)?;
            for (dx, z, stair) in [(0, 0, north), (0, 4, south), (-2, 2, east), (2, 2, west)] {
                self.put([x + dx, 10, z], stair)?;
            }
        }
        self.shell([8, 0, 0], [12, 4, 4])?;
        self.fill([9, 1, 0], [11, 3, 4], d.air)?;
        for [x, y] in [[9, 1], [9, 2], [9, 3], [10, 3], [11, 3], [11, 2], [11, 1]] {
            self.put([x, y, 1], d.cut)?;
        }
        for x in [4, 12] {
            self.shell([x, 1, 1], [x + 4, 3, 3])?;
            self.fill([x, 1, 2], [x + 4, 2, 2], d.air)?;
        }
        self.fill([5, 4, 5], [15, 4, 15], d.stone)?;
        self.fill([9, 4, 9], [11, 4, 11], d.air)?;
        for z in [8, 12] {
            for x in [8, 12] {
                self.fill([x, 1, z], [x, 3, z], d.cut)?;
            }
        }
        Ok(())
    }

    fn galleries(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        let [north, _, east, west] = d.steps.map(|states| states[self.frame.face]);
        for x in [1, 16] {
            self.fill([x, 1, 5], [x + 3, 4, 11], d.stone)?;
        }
        for x in [6, 14] {
            self.fill([x, 7, 9], [x, 7, 11], d.stone)?;
        }
        for x in [5, 15] {
            self.fill([x, 5, 9], [x, 7, 11], d.cut)?;
        }
        for x in [5, 15] {
            self.put([x, 5, 10], d.air)?;
            self.put([x, 6, 10], d.air)?;
            self.put([if x == 5 { 6 } else { 14 }, 6, 10], d.air)?;
        }
        for x in [2, 18] {
            self.fill([x, 4, 4], [x, 6, 4], d.air)?;
        }
        for x in [2, 18] {
            self.put([x, 4, 5], north)?;
            self.put([x, 3, 4], north)?;
        }
        for x in [1, 18] {
            self.fill([x, 1, 3], [x + 1, 2, 3], d.stone)?;
        }
        for (y, state) in [(1, d.stone), (2, d.slab)] {
            for x in [1, 19] {
                self.put([x, y, 2], state)?;
            }
        }
        self.put([2, 1, 2], west)?;
        self.put([18, 1, 2], east)?;
        for x in [4, 16] {
            self.fill([x, 3, 5], [x, 3, 17], d.stone)?;
        }
        for x in [3, 15] {
            self.fill([x, 1, 5], [x + 1, 2, 16], d.air)?;
        }
        for z in (5..=17).step_by(2) {
            for x in [4, 16] {
                self.put([x, 1, z], d.cut)?;
                self.put([x, 2, z], d.carved)?;
            }
        }
        Ok(())
    }

    fn mosaics(&mut self) -> Result<(), Error> {
        let d = &self.table.desert;
        for [dx, dz] in [
            [0, -3],
            [0, -2],
            [-1, -1],
            [1, -1],
            [-2, 0],
            [2, 0],
            [-3, 0],
            [3, 0],
            [-1, 1],
            [1, 1],
            [0, 2],
            [0, 3],
        ] {
            self.put([10 + dx, 0, 10 + dz], d.orange)?;
        }
        self.put([10, 0, 10], d.blue)?;
        let bar = [d.cut, d.orange, d.cut];
        let eye = [d.orange, d.carved, d.orange];
        let tile = [bar, bar, eye, bar, eye, [d.orange; 3], [d.cut; 3]];
        for (x, side) in [(0, true), (20, true), (2, false), (18, false)] {
            for (y, row) in (2..=8).zip(tile) {
                for (i, color) in (1..=3).zip(row) {
                    let at = if side { [x, y, i] } else { [x + i - 2, y, 0] };
                    self.put(at, color)?;
                }
            }
        }
        self.fill([8, 4, 0], [12, 6, 0], d.cut)?;
        self.put([8, 6, 0], d.air)?;
        self.put([12, 6, 0], d.air)?;
        for (x, color) in (9..=11).zip(eye) {
            self.put([x, 5, 0], color)?;
        }
        Ok(())
    }

    fn vault(&mut self, piece: &mut Compound) -> Result<(), Error> {
        let d = &self.table.desert;
        for (bottom, top, state) in [
            (-14, -11, d.cut),
            (-10, -10, d.carved),
            (-9, -9, d.cut),
            (-8, -1, d.stone),
        ] {
            self.fill([8, bottom, 8], [12, top, 12], state)?;
        }
        self.fill([9, -11, 9], [11, -1, 11], d.air)?;
        self.put([10, -11, 10], d.plate)?;
        self.fill([9, -13, 9], [11, -13, 11], d.tnt)?;
        for [dx, dz] in [[-1, 0], [1, 0], [0, -1], [0, 1]] {
            self.put([10 + 2 * dx, -11, 10 + 2 * dz], d.air)?;
            self.put([10 + 2 * dx, -10, 10 + 2 * dz], d.air)?;
            self.put([10 + 3 * dx, -10, 10 + 3 * dz], d.carved)?;
            self.put([10 + 3 * dx, -11, 10 + 3 * dz], d.cut)?;
        }
        for (x, z, key) in [
            (10, 8, "hasPlacedChest2"),
            (12, 10, "hasPlacedChest3"),
            (10, 12, "hasPlacedChest0"),
            (8, 10, "hasPlacedChest1"),
        ] {
            self.flagged_chest(piece, key, [x, -11, z], "minecraft:chests/desert_pyramid")?;
        }
        Ok(())
    }
}
