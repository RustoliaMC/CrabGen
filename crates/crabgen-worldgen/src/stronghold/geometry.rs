//! Oriented piece boxes and child exits, all in absolute blocks.

use super::{Bounds, Error, Random, RandomSource};
use Direction::{East, North, South, West};
use Kind::{
    Chest, Crossing, Filler, Five, Left, Library, Portal, Prison, Right, Stairs, Start, Straight,
    StraightStairs,
};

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

    pub(super) fn id(self) -> i32 {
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

    fn opposite(self) -> Self {
        match self {
            North => South,
            South => North,
            West => East,
            East => West,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Start,
    Straight,
    Prison,
    Left,
    Right,
    Crossing,
    StraightStairs,
    Stairs,
    Five,
    Chest,
    Library,
    Portal,
    Filler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Door {
    pub at: [i32; 3],
    pub facing: Direction,
    pub depth: i32,
}

impl Door {
    pub(super) fn bounds(self, kind: Kind) -> Bounds {
        // Each doorway is horizontally offset from the side of its piece.
        // Start uses the unshifted lower corner rather than an entry door.
        let (side, down, width, height, length) = match kind {
            Start => (0, 0, 5, 11, 5),
            Straight | Chest => (1, 1, 5, 5, 7),
            Prison => (1, 1, 9, 5, 11),
            Left | Right => (1, 1, 5, 5, 5),
            Crossing => (4, 1, 11, 7, 11),
            StraightStairs => (1, 7, 5, 11, 8),
            Stairs => (1, 7, 5, 11, 5),
            Five => (4, 3, 10, 9, 11),
            Library => (4, 1, 14, 11, 15),
            Portal => (4, 1, 11, 8, 16),
            Filler => (1, 1, 5, 5, 4),
        };
        let axis = self.facing.axis();
        let mut min = self.at;
        min[1] -= down;
        min[2 - axis] -= side;
        if kind != Start && matches!(self.facing, North | West) {
            min[axis] -= length - 1;
        }
        let mut max = min;
        max[axis] += length - 1;
        max[1] += height - 1;
        max[2 - axis] += width - 1;
        Bounds { min, max }
    }

    fn filler(self, length: i32) -> Bounds {
        let mut area = self.bounds(Filler);
        let axis = self.facing.axis();
        if matches!(self.facing, North | West) {
            area.min[axis] += 4 - length;
        } else {
            area.max[axis] -= 4 - length;
        }
        area
    }

    pub(super) fn fit(self, kind: Kind, pieces: &[Piece]) -> Option<Bounds> {
        let mut area = self.bounds(kind);
        let blocked = |area| pieces.iter().find(|p| intersects(area, p.bounds));
        if kind == Filler {
            // A short connector may end one block inside the first room it
            // reaches. Probe a four-block corridor before trying shorter ones.
            let obstacle = blocked(area)?.bounds;
            if area.min[1] <= 1 || area.min[1] != obstacle.min[1] {
                return None;
            }
            return [2, 1]
                .into_iter()
                .find(|&n| !intersects(self.filler(n), obstacle))
                .map(|n| self.filler(n + 1));
        }
        if area.min[1] <= 10 {
            return None;
        }
        if blocked(area).is_none() {
            return Some(area);
        }
        if kind != Library {
            return None;
        }
        area.max[1] = area.min[1] + 5;
        blocked(area).is_none().then_some(area)
    }
}

fn intersects(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.min[i] <= b.max[i] && a.max[i] >= b.min[i])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub kind: Kind,
    pub entrance: Door,
    pub bounds: Bounds,
    pub door_type: &'static str,
    pub branches: [bool; 4],
    pub variant: i32,
}

impl Piece {
    pub(super) fn shifted(&self, shift: i32) -> Bounds {
        let mut area = self.bounds;
        area.min[1] += shift;
        area.max[1] += shift;
        area
    }
    pub(super) fn new(
        kind: Kind,
        entrance: Door,
        bounds: Bounds,
        random: &mut Random,
    ) -> Result<Self, Error> {
        let door_type = if matches!(kind, Start | Portal | Filler) {
            "OPENING"
        } else {
            match random.next_int_bound(5)? {
                2 => "WOOD_DOOR",
                3 => "GRATES",
                4 => "IRON_DOOR",
                _ => "OPENING",
            }
        };
        let branches = match kind {
            Straight => [
                random.next_int_bound(2)? == 0,
                random.next_int_bound(2)? == 0,
                false,
                false,
            ],
            Five => [
                random.next_bool(),
                random.next_bool(),
                random.next_bool(),
                random.next_int_bound(3)? > 0,
            ],
            _ => [false; 4],
        };
        let variant = if kind == Crossing {
            random.next_int_bound(5)?
        } else {
            0
        };
        Ok(Self {
            kind,
            entrance,
            bounds,
            door_type,
            branches,
            variant,
        })
    }

    pub(super) fn exits(self) -> Vec<Door> {
        let mut doors = Vec::new();
        let facing = self.entrance.facing;
        let left = match facing {
            North | South => West,
            West | East => North,
        };
        let right = left.opposite();
        let Bounds { min, max } = self.bounds;
        let mut add = |direction: Direction, across: i32, up: i32| {
            let mut at = min;
            let axis = direction.axis();
            at[2 - axis] += across;
            at[1] += up;
            at[axis] = match direction {
                North | West => min[axis] - 1,
                East | South => max[axis] + 1,
            };
            doors.push(Door {
                at,
                facing: direction,
                depth: self.entrance.depth + 1,
            });
        };
        match self.kind {
            Start | Prison | Chest | Stairs | StraightStairs => add(facing, 1, 1),
            Straight => {
                add(facing, 1, 1);
                if self.branches[0] {
                    add(left, 2, 1);
                }
                if self.branches[1] {
                    add(right, 2, 1);
                }
            }
            Left | Right => {
                let use_left = (self.kind == Left) == matches!(facing, North | East);
                add(if use_left { left } else { right }, 1, 1);
            }
            Crossing => {
                add(facing, 4, 1);
                add(left, 4, 1);
                add(right, 4, 1);
            }
            Five => {
                add(facing, 5, 1);
                let (a, b) = if matches!(facing, North | West) {
                    (5, 3)
                } else {
                    (3, 5)
                };
                let sides = [(left, 1, a), (left, 7, b), (right, 1, a), (right, 7, b)];
                for (available, (direction, across, up)) in self.branches.into_iter().zip(sides) {
                    if available {
                        add(direction, across, up);
                    }
                }
            }
            Library | Portal | Filler => (),
        }
        doors
    }
}
