//! Interior order within one storey. Corridors precede partitions and rooms.

use super::{
    Error, Floor, Layout, Pos, add, cell_origin, draw,
    grid::{
        CARDINAL, CARPET, DOOR, Direction,
        Direction::{East, North, South, West},
        HALL, ROOM, STAIR, cells,
    },
};

impl Layout<'_> {
    pub(super) fn interior(&mut self, level: usize, floor: &Floor) -> Result<(), Error> {
        let ground = level == 0;
        let y = [0, 8, 19][level];
        for cell in cells().filter(|&c| floor.plan.get(c) == HALL) {
            let pos = cell_origin(cell, y);
            self.place("corridor_floor", pos, 0)?;
            for edge in CARDINAL {
                let adjacent = edge.step(cell);
                if floor.plan.get(adjacent) == HALL || floor.rooms.get(adjacent) & CARPET != 0 {
                    self.carpet(edge, pos, ground)?;
                }
            }
        }
        let (wall, door) = if ground {
            ("indoors_wall_1", "indoors_door_1")
        } else {
            ("indoors_wall_2", "indoors_door_2")
        };
        for cell in cells() {
            let kind = floor.plan.get(cell);
            let stair = level == 2 && kind == STAIR;
            if kind != ROOM && !stair {
                continue;
            }
            let label = floor.rooms.get(cell);
            let open = stair && label & CARPET != 0;
            let entry = if label & DOOR != 0 {
                let sides: Vec<_> = CARDINAL
                    .into_iter()
                    .filter(|d| floor.plan.get(d.step(cell)) == HALL)
                    .collect();
                if sides.is_empty() {
                    None
                } else {
                    Some(sides[draw(&mut self.random, sides.len())?])
                }
            } else {
                None
            };
            let pos = add(cell_origin(cell, y), [-1, 0, 0]);
            for (edge, offset, turn) in [
                (West, [0, 0, 0], 0),
                (East, [8, 0, 0], 0),
                (South, [7, 0, 7], 1),
                (North, [7, 0, -1], 1),
            ] {
                let other = edge.step(cell);
                let partition = match edge {
                    West | South => floor.plan.inside(other) && !floor.same(cell, other),
                    East | North => floor.plan.get(other) == HALL && !open,
                };
                if partition {
                    self.place(
                        if entry == Some(edge) { door } else { wall },
                        add(pos, offset),
                        turn,
                    )?;
                }
            }
            self.room(floor, cell, pos, entry, ground)?;
        }
        Ok(())
    }

    fn carpet(&mut self, edge: Direction, pos: Pos, ground: bool) -> Result<(), Error> {
        let (name, offset) = match edge {
            North => ("carpet_north", [1, 1, 0]),
            East => ("carpet_east", [5, 1, 1]),
            South => (
                if ground {
                    "carpet_south_1"
                } else {
                    "carpet_south_2"
                },
                [-1, 0, 5],
            ),
            West => (
                if ground {
                    "carpet_west_1"
                } else {
                    "carpet_west_2"
                },
                [-1, 0, -1],
            ),
        };
        self.place(name, add(pos, offset), 0)
    }
}
