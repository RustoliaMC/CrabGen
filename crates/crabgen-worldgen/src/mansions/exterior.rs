//! Trace the outside walls, then emit each roof in three ordered passes.
use super::{
    Error, Floor, Layout, Pos, add, cell_origin,
    grid::{
        Cell,
        Direction::{East, North, South, West},
        Grid, cells,
    },
    rotate,
};

struct Wall {
    pos: Pos,
    turn: i32,
    template: &'static str,
}

impl Wall {
    fn offset(&self, x: i32, z: i32) -> Pos {
        add(self.pos, rotate([x, 0, z], self.turn))
    }
    fn segment(&mut self, layout: &mut Layout<'_>) -> Result<(), Error> {
        layout.place(self.template, self.offset(7, 0), self.turn)?;
        self.pos = self.offset(0, 8);
        Ok(())
    }
    fn trace(
        &mut self,
        layout: &mut Layout<'_>,
        plan: &Grid,
        start: Cell,
        end: Cell,
    ) -> Result<(), Error> {
        let mut dir = South;
        let mut cell = start;
        // There are at most four directed states per cell on the 11 by 11
        // plan. Revisiting a state before the end would repeat the loop.
        for _ in 0..4 * 11 * 11 {
            let forward = dir.step(cell);
            let mut segment = true;
            if !plan.inside(forward) {
                layout.place("wall_corner", self.offset(0, -1), self.turn)?;
                self.pos = self.offset(6, -8);
                self.turn += 1;
                dir = dir.cw();
            } else if plan.inside(dir.ccw().step(forward)) {
                self.pos = self.offset(8, 6);
                self.turn -= 1;
                cell = forward;
                dir = dir.ccw();
                segment = false;
            } else {
                cell = forward;
            }
            if cell == end && dir == South {
                return Ok(());
            }
            if segment {
                self.segment(layout)?;
            }
        }
        Err(Error::Field("wall perimeter"))
    }
}

impl Layout<'_> {
    pub(super) fn exterior(&mut self, floors: &[Floor; 3]) -> Result<(), Error> {
        let lower = &floors[0].plan;
        let upper = &floors[2].plan;
        self.place("entrance", [-9, 0, 0], 0)?;
        let mut first = Wall {
            pos: [0, 0, 16],
            turn: 0,
            template: "wall_flat",
        };
        let mut second = Wall {
            pos: [0, 8, 16],
            turn: 0,
            template: "wall_window",
        };
        first.trace(self, lower, [8, 5], [8, 4])?;
        second.trace(self, lower, [8, 5], [8, 4])?;
        // Start at the easternmost cell of the first occupied row.
        if let Some(cell) = cells().map(|[x, z]| [10 - x, z]).find(|&c| upper.inside(c)) {
            let mut third = Wall {
                pos: add(first.pos, cell_origin(cell, 19)),
                turn: first.turn,
                template: "wall_window",
            };
            third.segment(self)?;
            third.trace(self, upper, cell, cell)?;
        }
        self.roof(lower, Some(upper), 16)?;
        self.roof(upper, None, 27)
    }

    fn roof(&mut self, plan: &Grid, above: Option<&Grid>, height: i32) -> Result<(), Error> {
        let exposed = |&c: &Cell| plan.inside(c) && !above.is_some_and(|g| g.inside(c));
        for cell in cells().filter(exposed) {
            let pos = cell_origin(cell, height);
            self.place("roof", add(pos, [0, 3, 0]), 0)?;
            for (edge, x, z, turn) in [
                (East, 6, 0, 0),
                (West, 0, 7, 2),
                (North, -1, 0, -1),
                (South, 6, 6, 1),
            ] {
                if !plan.inside(edge.step(cell)) {
                    self.place("roof_front", add(pos, [x, 0, z]), turn)?;
                }
            }
        }
        if let Some(upper) = above {
            for cell in cells().filter(|&c| plan.inside(c) && upper.inside(c)) {
                let pos = cell_origin(cell, height);
                for (edge, x, z, turn) in [
                    (East, 7, 0, 0),
                    (West, -1, 6, 2),
                    (North, 0, -1, -1),
                    (South, 6, 7, 1),
                ] {
                    if !plan.inside(edge.step(cell)) {
                        self.place("small_wall", add(pos, [x, 0, z]), turn)?;
                    }
                }
                for (a, b, x, z, turn) in [
                    (East, North, 7, -2, 0),
                    (East, South, 8, 7, 1),
                    (West, North, -2, -1, -1),
                    (West, South, -1, 8, 2),
                ] {
                    if !plan.inside(a.step(cell)) && !plan.inside(b.step(cell)) {
                        self.place("small_wall_corner", add(pos, [x, 0, z]), turn)?;
                    }
                }
            }
        }
        for cell in cells().filter(exposed) {
            let pos = cell_origin(cell, height);
            for (side, edge, outer, inner) in [
                (East, South, (6, 6, 0), (6, 5, 0)),
                (East, North, (6, 0, -1), (9, -2, 1)),
                (West, South, (0, 6, 1), (-3, 8, -1)),
                (West, North, (0, 0, 2), (0, 1, 2)),
            ] {
                if plan.inside(side.step(cell)) {
                    continue;
                }
                let (name, (x, z, turn)) = if !plan.inside(edge.step(cell)) {
                    ("roof_corner", outer)
                } else if plan.inside(side.step(edge.step(cell))) {
                    ("roof_inner_corner", inner)
                } else {
                    continue;
                };
                self.place(name, add(pos, [x, 0, z]), turn)?;
            }
        }
        Ok(())
    }
}
