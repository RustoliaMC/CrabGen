//! Oriented boxes and child attachment positions.

use super::{Bounds, Compound, Error, Pos, Random, RandomSource, Tag};
use Direction::{East, North, South, West};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    pub(super) fn draw(random: &mut Random) -> Result<Self, Error> {
        Ok(match random.next_int_bound(4)? {
            0 => North,
            1 => East,
            2 => South,
            _ => West,
        })
    }

    fn id(self) -> i32 {
        match self {
            South => 0,
            West => 1,
            North => 2,
            East => 3,
        }
    }

    fn axis(self) -> usize {
        match self {
            North | South => 2,
            West | East => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Room {
    Bridge,
    Crossing,
    Junction,
    Stairs,
    Throne,
    Entrance,
    Corridor,
    Intersection,
    Right,
    Left,
    Descent,
    Balcony,
    Garden,
    End,
}

impl Room {
    fn plan(self) -> (&'static str, i32, i32, [i32; 3]) {
        match self {
            Self::Bridge => ("nebs", 1, 3, [5, 10, 19]),
            Self::Crossing => ("nebcr", 8, 3, [19, 10, 19]),
            Self::Junction => ("nerc", 2, 0, [7, 9, 7]),
            Self::Stairs => ("nesr", 2, 0, [7, 11, 7]),
            Self::Throne => ("nemt", 2, 0, [7, 8, 9]),
            Self::Entrance => ("nece", 5, 3, [13, 14, 13]),
            Self::Corridor => ("nesc", 1, 0, [5, 7, 5]),
            Self::Intersection => ("nescsc", 1, 0, [5, 7, 5]),
            Self::Right => ("nescrt", 1, 0, [5, 7, 5]),
            Self::Left => ("nesclt", 1, 0, [5, 7, 5]),
            Self::Descent => ("neccs", 1, 7, [5, 14, 10]),
            Self::Balcony => ("nectb", 3, 0, [9, 7, 9]),
            Self::Garden => ("necsr", 5, 3, [13, 14, 13]),
            Self::End => ("nebef", 1, 3, [5, 10, 8]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Door {
    pub at: Pos,
    pub facing: Direction,
    pub depth: i32,
}

impl Door {
    pub(super) fn bounds(self, room: Room) -> Bounds {
        let (_, side, down, [width, height, length]) = room.plan();
        let axis = self.facing.axis();
        let mut min = self.at;
        if self.depth != 0 {
            min[1] -= down;
            min[2 - axis] -= side;
            if matches!(self.facing, North | West) {
                min[axis] -= length - 1;
            }
        }
        let mut max = min;
        max[axis] += length - 1;
        max[1] += height - 1;
        max[2 - axis] += width - 1;
        Bounds { min, max }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    pub room: Room,
    pub door: Door,
    pub bounds: Bounds,
    pub extra: i32,
}

impl Piece {
    pub(super) fn exit(self, side: Direction, across: i32, up: i32) -> Door {
        let Bounds { min, max } = self.bounds;
        let mut at = min;
        let axis = side.axis();
        at[2 - axis] += across;
        at[1] += up;
        at[axis] = match side {
            North | West => min[axis] - 1,
            East | South => max[axis] + 1,
        };
        Door {
            at,
            facing: side,
            depth: self.door.depth + 1,
        }
    }

    pub(super) fn tag(self, shift: i32) -> Compound {
        let mut bounds = self.bounds;
        bounds.min[1] += shift;
        bounds.max[1] += shift;
        let mut tag = Compound::from([
            (
                "BB".into(),
                Tag::IntArray([bounds.min, bounds.max].concat()),
            ),
            (
                "id".into(),
                Tag::String(format!("minecraft:{}", self.room.plan().0)),
            ),
            ("GD".into(), Tag::Int(self.door.depth)),
            ("O".into(), Tag::Int(self.door.facing.id())),
        ]);
        match self.room {
            Room::Throne => {
                tag.insert("Mob".into(), Tag::Byte(0));
            }
            Room::Left | Room::Right => {
                tag.insert("Chest".into(), Tag::Byte(i8::from(self.extra != 0)));
            }
            Room::End => {
                tag.insert("Seed".into(), Tag::Int(self.extra));
            }
            _ => (),
        }
        tag
    }
}
