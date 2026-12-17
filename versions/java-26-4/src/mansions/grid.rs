//! Plan corridors and assign room groups before placing any templates.

use super::{Error, Random, RandomSource, draw};
use Direction::{East, North, South, West};

pub(super) const ROOM: i32 = 2;
pub(super) const HALL: i32 = 1;
pub(super) const STAIR: i32 = 3;
const OUTSIDE: i32 = 5;

// Room labels share the low 16 bits. The higher bits select a shape and
// mark its controlling cell, corridor access and staircase connections.
pub(super) const SINGLE: i32 = 1 << 16;
pub(super) const DOUBLE: i32 = 2 << 16;
pub(super) const SQUARE: i32 = 4 << 16;
pub(super) const SHAPE: i32 = 15 << 16;
pub(super) const OWNER: i32 = 1 << 20;
pub(super) const DOOR: i32 = 1 << 21;
pub(super) const ASCEND: i32 = 1 << 22;
pub(super) const CARPET: i32 = 1 << 23;

pub(super) type Cell = [i32; 2];
pub(super) const CARDINAL: [Direction; 4] = [North, East, South, West];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    pub(super) fn cw(self) -> Self {
        match self {
            North => East,
            East => South,
            South => West,
            West => North,
        }
    }
    pub(super) fn ccw(self) -> Self {
        self.cw().opposite()
    }
    pub(super) fn opposite(self) -> Self {
        self.cw().cw()
    }
    pub(super) fn step(self, [x, z]: Cell) -> Cell {
        match self {
            North => [x, z - 1],
            East => [x + 1, z],
            South => [x, z + 1],
            West => [x - 1, z],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Grid([[i32; 11]; 11]);

pub(super) fn cells() -> impl Iterator<Item = Cell> {
    (0..11).flat_map(|z| (0..11).map(move |x| [x, z]))
}

impl Grid {
    fn index([x, z]: Cell) -> Option<[usize; 2]> {
        let x = usize::try_from(x).ok()?;
        let z = usize::try_from(z).ok()?;
        (x < 11 && z < 11).then_some([x, z])
    }
    pub(super) fn get(&self, at: Cell) -> i32 {
        Self::index(at).map_or(OUTSIDE, |[x, z]| self.0[z][x])
    }
    fn set(&mut self, at: Cell, value: i32) {
        if let Some([x, z]) = Self::index(at) {
            self.0[z][x] = value;
        }
    }
    pub(super) fn inside(&self, at: Cell) -> bool {
        matches!(self.get(at), 1..=4)
    }
    fn fill(&mut self, [x0, z0]: Cell, [x1, z1]: Cell, value: i32) {
        for z in z0..=z1 {
            for x in x0..=x1 {
                self.set([x, z], value);
            }
        }
    }
    fn base(random: &mut Random) -> Result<Self, Error> {
        let mut grid = Self::default();
        grid.fill([7, 4], [8, 5], STAIR);
        grid.fill([6, 4], [6, 5], ROOM);
        grid.fill([9, 2], [10, 7], OUTSIDE);
        grid.fill([8, 2], [8, 3], HALL);
        grid.fill([8, 6], [8, 7], HALL);
        grid.set([6, 3], HALL);
        grid.set([6, 6], HALL);
        grid.fill([0, 0], [10, 1], OUTSIDE);
        grid.fill([0, 9], [10, 10], OUTSIDE);
        for (pos, depth) in [([7, 2], 6), ([7, 7], 6), ([5, 3], 3), ([5, 6], 3)] {
            grid.hall(pos, West, depth, random)?;
        }
        grid.close_gaps();
        Ok(grid)
    }
    fn hall(
        &mut self,
        at: Cell,
        forward: Direction,
        depth: i32,
        random: &mut Random,
    ) -> Result<(), Error> {
        if depth == 0 {
            return Ok(());
        }
        self.set(at, HALL);
        let next = forward.step(at);
        if self.get(next) == 0 {
            self.set(next, HALL);
        }
        for _ in 0..8 {
            // The horizontal data index runs south, west, north, east.
            let dir = [South, West, North, East][draw(random, 4)?];
            if dir == forward.opposite() || (dir == East && random.next_bool()) {
                continue;
            }
            let turn = dir.step(next);
            if self.get(turn) == 0 && self.get(dir.step(turn)) == 0 {
                self.hall(turn, dir, depth - 1, random)?;
                break;
            }
        }
        let a = forward.cw();
        let b = forward.ccw();
        for cell in [
            a.step(at),
            b.step(at),
            a.step(next),
            b.step(next),
            forward.step(next),
            a.step(a.step(at)),
            b.step(b.step(at)),
        ] {
            if self.get(cell) == 0 {
                self.set(cell, ROOM);
            }
        }
        Ok(())
    }
    fn close_gaps(&mut self) {
        loop {
            let mut changed = false;
            for at in cells() {
                if self.get(at) != 0 {
                    continue;
                }
                let sides = CARDINAL
                    .iter()
                    .filter(|dir| self.inside(dir.step(at)))
                    .count();
                let diagonals = || {
                    CARDINAL
                        .iter()
                        .filter(|dir| self.inside(dir.cw().step(dir.step(at))))
                        .count()
                };
                if sides >= 3 || (sides == 2 && diagonals() <= 1) {
                    self.set(at, ROOM);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Floor {
    pub plan: Grid,
    pub rooms: Grid,
}

impl Floor {
    pub(super) fn build(random: &mut Random) -> Result<[Self; 3], Error> {
        let plan = Grid::base(random)?;
        let mut lower = Self {
            plan: plan.clone(),
            rooms: Grid::default(),
        };
        let mut middle = Self {
            plan,
            rooms: Grid::default(),
        };
        for floor in [&mut lower, &mut middle] {
            floor.assign(random)?;
            floor.rooms.fill([8, 4], [8, 5], CARPET);
        }
        let mut upper = middle.upper(random)?;
        upper.assign(random)?;
        Ok([lower, middle, upper])
    }
    pub(super) fn same(&self, a: Cell, b: Cell) -> bool {
        self.rooms.get(a) & 0xffff == self.rooms.get(b) & 0xffff
    }
    pub(super) fn partner(&self, cell: Cell) -> Result<Direction, Error> {
        CARDINAL
            .into_iter()
            .find(|d| self.same(cell, d.step(cell)))
            .ok_or(Error::Field("room partner"))
    }
    fn upper(&mut self, random: &mut Random) -> Result<Self, Error> {
        let options: Vec<_> = cells()
            .filter(|&cell| self.rooms.get(cell) & (SHAPE | DOOR) == (DOUBLE | DOOR))
            .collect();
        let mut upper = Self::default();
        if options.is_empty() {
            upper.plan.fill([0, 0], [10, 10], OUTSIDE);
            return Ok(upper);
        }
        let stair = options[draw(random, options.len())?];
        let landing = self.partner(stair)?.step(stair);
        for at in cells().filter(|&at| !self.plan.inside(at)) {
            upper.plan.set(at, OUTSIDE);
        }
        upper.plan.set(stair, STAIR);
        upper.plan.set(landing, STAIR);
        upper.rooms.set(landing, CARPET);
        let exits: Vec<_> = CARDINAL
            .into_iter()
            .filter(|d| upper.plan.get(d.step(landing)) == 0)
            .collect();
        if exits.is_empty() {
            upper.plan.fill([0, 0], [10, 10], OUTSIDE);
            return Ok(upper);
        }
        self.rooms.set(stair, self.rooms.get(stair) | ASCEND);
        let dir = exits[draw(random, exits.len())?];
        upper.plan.hall(dir.step(landing), dir, 4, random)?;
        upper.plan.close_gaps();
        Ok(upper)
    }

    fn assign(&mut self, random: &mut Random) -> Result<(), Error> {
        let mut order: Vec<_> = cells().filter(|&at| self.plan.get(at) == ROOM).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, draw(random, i + 1)?);
        }
        let mut group = 10;
        for at in order {
            if self.rooms.get(at) != 0 {
                continue;
            }
            let (min, max, shape) = self.footprint(at);
            let x = usize::from(!random.next_bool());
            let z = usize::from(!random.next_bool());
            let corners = [min, max];
            let owner = [[x, z], [1 - x, 1 - z], [1 - x, z], [x, 1 - z]]
                .map(|[i, j]| [corners[i][0], corners[j][1]])
                .into_iter()
                .find(|&cell| CARDINAL.iter().any(|d| self.plan.get(d.step(cell)) == HALL));
            let flags = if owner.is_some() { OWNER | DOOR } else { OWNER };
            self.rooms.fill(min, max, shape | group);
            self.rooms.set(owner.unwrap_or(min), shape | group | flags);
            group += 1;
        }
        Ok(())
    }
    fn footprint(&self, at: Cell) -> (Cell, Cell, i32) {
        let free = |cell| self.rooms.get(cell) == 0 && self.plan.get(cell) == ROOM;
        // The fourth diagonal is intentionally absent. Retrying it would
        // consume the same cells as a later room in a different grouping.
        for (a, b) in [(East, South), (West, South), (West, North)] {
            let other = a.step(b.step(at));
            if free(a.step(at)) && free(b.step(at)) && free(other) {
                return rectangle(at, other, SQUARE);
            }
        }
        for direction in [East, South, West, North] {
            let other = direction.step(at);
            if free(other) {
                return rectangle(at, other, DOUBLE);
            }
        }
        (at, at, SINGLE)
    }
}

fn rectangle([x, z]: Cell, [u, v]: Cell, shape: i32) -> (Cell, Cell, i32) {
    ([x.min(u), z.min(v)], [x.max(u), z.max(v)], shape)
}
