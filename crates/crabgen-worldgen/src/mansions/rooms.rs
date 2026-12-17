//! Match doorway and extension directions to template anchors.
//!
//! A room's first cell is in the unrotated plan. Its local turn composes
//! with the mansion rotation, while the mirror applies to the template.

use super::{
    Cell, Error, Floor, Layout, Mirror, Pos, RandomSource, add,
    grid::{
        ASCEND, DOUBLE, Direction,
        Direction::{East, North, South, West},
        OWNER, SHAPE, SINGLE, SQUARE,
    },
};
use Mirror::{FrontBack, LeftRight, None as Plain};

impl Layout<'_> {
    pub(super) fn room(
        &mut self,
        floor: &Floor,
        cell: Cell,
        pos: Pos,
        entry: Option<Direction>,
        ground: bool,
    ) -> Result<(), Error> {
        let label = floor.rooms.get(cell);
        if label & OWNER == 0 {
            return Ok(());
        }
        match label & SHAPE {
            SINGLE => self.single(pos, entry, ground),
            DOUBLE => self.double(
                pos,
                entry,
                floor.partner(cell)?,
                ground,
                label & ASCEND != 0,
            ),
            SQUARE => {
                if let Some(door) = entry {
                    let side = door.cw();
                    let extension = if floor.same(cell, side.step(cell)) {
                        side
                    } else {
                        side.opposite()
                    };
                    self.square(pos, door, extension, ground)
                } else {
                    self.place("2x2_s1", add(pos, [1, 0, 0]), 0)
                }
            }
            _ => Err(Error::Field("room shape")),
        }
    }

    fn numbered(&mut self, prefix: &str, choices: i32) -> Result<String, Error> {
        let number = self.random.next_int_bound(choices)? + 1;
        Ok(format!("{prefix}{number}"))
    }

    fn single(&mut self, pos: Pos, entry: Option<Direction>, ground: bool) -> Result<(), Error> {
        // The regular room draw happens even for a secret room.
        let mut name = self.numbered(if ground { "1x1_a" } else { "1x1_b" }, 5)?;
        let (x, z, turn) = match entry {
            Some(East) => (1, 0, 0),
            Some(North) => (1, 6, -1),
            Some(West) => (7, 6, 2),
            Some(South) => (7, 0, 1),
            None => {
                name = self.numbered("1x1_as", 4)?;
                (1, 0, 0)
            }
        };
        self.place(&name, add(pos, [x, 0, z]), turn)
    }

    fn double(
        &mut self,
        pos: Pos,
        entry: Option<Direction>,
        extension: Direction,
        ground: bool,
        stairs: bool,
    ) -> Result<(), Error> {
        let (x, z, turn, mirror) = match (entry, extension) {
            (Some(East) | None, South) => (1, 0, 0, Plain),
            (Some(East), North) => (1, 6, 0, LeftRight),
            (Some(West), North) => (7, 6, 2, Plain),
            (Some(West), South) => (7, 0, 0, FrontBack),
            (Some(South), East) => (1, 0, 1, LeftRight),
            (Some(South), West) => (7, 0, 1, Plain),
            (Some(North), West) => (7, 6, 1, FrontBack),
            (Some(North), East) => (1, 6, -1, Plain),
            (Some(South), North) => (1, -8, 0, Plain),
            (Some(North), South) => (7, 14, 2, Plain),
            (Some(West) | None, East) => (15, 0, 1, Plain),
            (Some(East), West) => (-7, 6, -1, Plain),
            _ => return Err(Error::Field("double room direction")),
        };
        let front = entry == Some(extension.opposite());
        let name = if entry.is_none() {
            if ground {
                self.numbered("1x2_s", 2)?
            } else {
                self.numbered("1x2_se", 1)?
            }
        } else if stairs {
            if front {
                "1x2_d_stairs".into()
            } else {
                "1x2_c_stairs".into()
            }
        } else {
            let (prefix, count) = match (ground, front) {
                (true, false) => ("1x2_a", 9),
                (true, true) => ("1x2_b", 5),
                (false, false) => ("1x2_c", 4),
                (false, true) => ("1x2_d", 5),
            };
            self.numbered(prefix, count)?
        };
        self.emit(&name, add(pos, [x, 0, z]), turn, mirror)
    }

    fn square(
        &mut self,
        pos: Pos,
        door: Direction,
        extension: Direction,
        ground: bool,
    ) -> Result<(), Error> {
        let (x, z, turn, mirror) = match (door, extension) {
            (East, South) => (-7, 0, 0, Plain),
            (East, North) => (-7, 6, 0, LeftRight),
            (North, East) => (1, 14, -1, Plain),
            (North, West) => (7, 14, -1, LeftRight),
            (South, West) => (7, -8, 1, Plain),
            (South, East) => (1, -8, 1, LeftRight),
            (West, North) => (15, 6, 2, Plain),
            (West, South) => (15, 0, 0, FrontBack),
            _ => return Err(Error::Field("square room direction")),
        };
        let name = if ground {
            self.numbered("2x2_a", 4)?
        } else {
            self.numbered("2x2_b", 5)?
        };
        self.emit(&name, add(pos, [x, 0, z]), turn, mirror)
    }
}
