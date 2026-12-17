//! Moss-covered jungle temple, upper chambers and basement.

mod mechanisms;

use super::{
    BlockRegistry, Compound, Effect, Error, OreWorld, Pos, RandomSource, Stage, StateId, Tag,
    building::oriented, feature_values,
};
use mechanisms::Traps;

#[derive(Debug)]
pub(super) struct Jungle {
    air: StateId,
    stone: StateId,
    moss: StateId,
    steps: [[StateId; 4]; 4],
    traps: Traps,
}

impl Jungle {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let get = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let stairs = get("cobblestone_stairs")?;
        let face = |v| {
            oriented(
                blocks,
                feature_values::replace(blocks, stairs, "facing", v)?,
            )
        };
        Ok(Self {
            air: get("air")?,
            stone: get("cobblestone")?,
            moss: get("mossy_cobblestone")?,
            steps: [face("north")?, face("south")?, face("east")?, face("west")?],
            traps: Traps::load(blocks)?,
        })
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn temple(&mut self, piece: &mut Compound) -> Result<(), Error> {
        if piece.get("id").and_then(Tag::as_str) != Some("minecraft:tejp") {
            return Err(Error::Field("jungle temple"));
        }
        if self.average(piece)? {
            self.rooms()?;
            self.roofline()?;
            self.stairs()?;
            self.basement()?;
            self.tripwires(piece)?;
            self.levers(piece)?;
        }
        Ok(())
    }

    /// The selector rolls once per position, including cells later carved out.
    fn weathered(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        let jungle = &self.table.jungle;
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                for z in min[2]..=max[2] {
                    let block = if self.random.next_float() < 0.4 {
                        jungle.stone
                    } else {
                        jungle.moss
                    };
                    self.put([x, y, z], block)?;
                }
            }
        }
        Ok(())
    }

    fn rooms(&mut self) -> Result<(), Error> {
        let air = self.table.jungle.air;
        self.weathered([0, -4, 0], [11, 0, 14])?;
        for (base, top, inset) in [(1, 2, 2), (3, 6, 1)] {
            for z in [inset, 14 - inset] {
                self.weathered([inset, base, z], [11 - inset, top, z])?;
            }
            for x in [inset, 11 - inset] {
                self.weathered([x, base, 1 + inset], [x, top, 13 - inset])?;
            }
        }
        for (y, inset) in [(3, 2), (6, 2), (7, 3), (8, 4)] {
            self.weathered([inset, y, inset], [11 - inset, y, 14 - inset])?;
        }
        for [x, y, z, max_x, max_y, max_z] in [
            [3, 1, 3, 8, 2, 11],
            [4, 3, 6, 7, 3, 9],
            [2, 4, 2, 9, 5, 12],
            [4, 6, 5, 7, 6, 9],
            [5, 7, 6, 6, 7, 8],
            [5, 1, 2, 6, 2, 2],
            [5, 2, 12, 6, 2, 12],
            [5, 5, 1, 6, 5, 1],
            [5, 5, 13, 6, 5, 13],
        ] {
            self.fill([x, y, z], [max_x, max_y, max_z], air)?;
        }
        for z in [5, 9] {
            for x in [1, 10] {
                self.put([x, 5, z], air)?;
            }
        }
        Ok(())
    }

    fn roofline(&mut self) -> Result<(), Error> {
        for z in [0, 14] {
            for x in [2, 4, 7, 9] {
                self.weathered([x, 4, z], [x, 5, z])?;
            }
        }
        self.weathered([5, 6, 0], [6, 6, 0])?;
        for x in [0, 11] {
            for z in (2..=12).step_by(2) {
                self.weathered([x, 4, z], [x, 5, z])?;
            }
            for z in [5, 9] {
                self.weathered([x, 6, z], [x, 6, z])?;
            }
        }
        for inset in [2, 4] {
            for z in [inset, 14 - inset] {
                for x in [inset, 11 - inset] {
                    self.weathered([x, 5 + inset, z], [x, 9, z])?;
                }
            }
        }
        self.weathered([5, 9, 7], [6, 9, 7])
    }

    fn stairs(&mut self) -> Result<(), Error> {
        let jungle = &self.table.jungle;
        let [north, south, east, west] = jungle.steps.map(|states| states[self.frame.face]);
        self.fill([5, 9, 6], [6, 9, 6], north)?;
        self.fill([5, 9, 8], [6, 9, 8], south)?;
        self.fill([4, 0, 0], [7, 0, 0], north)?;
        for x in [4, 7] {
            for y in 1..=3 {
                self.put([x, y, 7 + y], north)?;
            }
        }
        for x in [4, 7] {
            self.weathered([x, 1, 9], [x, 1, 9])?;
        }
        self.weathered([4, 1, 10], [7, 2, 10])?;
        self.weathered([5, 4, 5], [6, 4, 5])?;
        self.put([4, 4, 5], east)?;
        self.put([7, 4, 5], west)?;
        for i in 0..4 {
            self.fill([5, -i, 6 + i], [6, -i, 6 + i], south)?;
            self.fill([5, -i, 7 + i], [6, -i, 9 + i], jungle.air)?;
        }
        Ok(())
    }

    fn basement(&mut self) -> Result<(), Error> {
        let air = self.table.jungle.air;
        self.fill([1, -3, 12], [10, -1, 13], air)?;
        self.fill([1, -3, 1], [3, -1, 13], air)?;
        self.fill([1, -3, 1], [9, -1, 5], air)?;
        for z in (1..=13).step_by(2) {
            self.weathered([1, -3, z], [1, -2, z])?;
        }
        for z in (2..=12).step_by(2) {
            self.weathered([1, -1, z], [3, -1, z])?;
        }
        self.weathered([2, -2, 1], [5, -2, 1])?;
        self.weathered([7, -2, 1], [9, -2, 1])?;
        self.weathered([6, -3, 1], [6, -3, 1])?;
        self.weathered([6, -1, 1], [6, -1, 1])
    }
}
