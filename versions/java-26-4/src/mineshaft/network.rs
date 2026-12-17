//! Depth-first layout before applying the whole network's vertical offset.

use super::{Bounds, Error, LegacyRandom, RandomSource, WorldgenRandom};
use Direction::{East, North, South, West};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    North,
    South,
    West,
    East,
}

impl Direction {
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

    fn sides(self) -> [Self; 2] {
        match self {
            North | South => [West, East],
            West | East => [North, South],
        }
    }

    fn exit(self, bounds: Bounds, across: i32, y: i32) -> [i32; 3] {
        let Bounds { min, max } = bounds;
        match self {
            North => [across, y, min[2] - 1],
            South => [across, y, max[2] + 1],
            West => [min[0] - 1, y, across],
            East => [max[0] + 1, y, across],
        }
    }

    // The connection is three blocks wide. Crossings extend an extra
    // block on either side. Stairs descend five blocks along their run.
    fn footprint(self, at: [i32; 3], length: i32, extra: i32, below: i32, above: i32) -> Bounds {
        let axis = self.axis();
        let across = 2 - axis;
        let mut min = at;
        let mut max = at;
        min[1] -= below;
        max[1] += above;
        min[across] -= extra;
        max[across] += extra + 2;
        match self {
            North | West => min[axis] -= length - 1,
            South | East => max[axis] += length - 1,
        }
        Bounds { min, max }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Shape {
    Room,
    Stairs(Direction),
    Crossing {
        direction: Direction,
        upper: bool,
    },
    Corridor {
        direction: Direction,
        sections: i32,
        rails: bool,
        spiders: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Piece {
    pub bounds: Bounds,
    pub depth: i32,
    pub shape: Shape,
}

#[derive(Debug)]
pub(super) struct Network {
    pub random: WorldgenRandom<LegacyRandom>,
    pub bounds: Bounds,
    pub pieces: Vec<Piece>,
    pub entrances: Vec<Bounds>,
    room: Bounds,
}

impl Network {
    pub(super) fn build(seed: i64, [cx, cz]: [i32; 2]) -> Result<Self, Error> {
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(seed, cx, cz);
        // The generator consumes one double even after placement approval.
        let _ = random.next_double();
        let x = cx * 16 + 2;
        let z = cz * 16 + 2;
        let room = Bounds {
            min: [x, 50, z],
            max: [
                x + 7 + random.next_int_bound(6)?,
                54 + random.next_int_bound(6)?,
                z + 7 + random.next_int_bound(6)?,
            ],
        };
        let mut network = Self {
            random,
            room,
            bounds: room,
            entrances: Vec::new(),
            pieces: vec![Piece {
                bounds: room,
                depth: 0,
                shape: Shape::Room,
            }],
        };
        for dir in [North, South, West, East] {
            network.doorways(dir)?;
        }
        Ok(network)
    }

    fn doorways(&mut self, dir: Direction) -> Result<(), Error> {
        let room = self.room;
        let axis = dir.axis();
        let across = 2 - axis;
        let span = room.max[across] - room.min[across] + 1;
        let height = (room.max[1] - room.min[1] - 3).max(1);
        let mut offset = 0;
        while offset < span {
            offset += self.random.next_int_bound(span)?;
            if offset + 3 > span {
                break;
            }
            let y = room.min[1] + 1 + self.random.next_int_bound(height)?;
            let at = dir.exit(room, room.min[across] + offset, y);
            if let Some(mut doorway) = self.grow(at, dir, 0)? {
                doorway.min[axis] = match dir {
                    North | West => room.min[axis],
                    South | East => room.max[axis] - 1,
                };
                doorway.max[axis] = doorway.min[axis] + 1;
                self.entrances.push(doorway);
            }
            offset += 4;
        }
        Ok(())
    }

    fn overlaps(&self, bounds: Bounds) -> bool {
        self.pieces.iter().any(|piece| {
            (0..3).all(|i| {
                bounds.min[i] <= piece.bounds.max[i] && bounds.max[i] >= piece.bounds.min[i]
            })
        })
    }

    fn choose(
        &mut self,
        at: [i32; 3],
        direction: Direction,
    ) -> Result<Option<(Bounds, Shape)>, Error> {
        let roll = self.random.next_int_bound(100)?;
        if roll >= 80 {
            let upper = self.random.next_int_bound(4)? == 0;
            let bounds = direction.footprint(at, 5, 1, 0, if upper { 6 } else { 2 });
            return Ok(
                (!self.overlaps(bounds)).then_some((bounds, Shape::Crossing { direction, upper }))
            );
        }
        if roll >= 70 {
            let bounds = direction.footprint(at, 9, 0, 5, 2);
            return Ok((!self.overlaps(bounds)).then_some((bounds, Shape::Stairs(direction))));
        }
        // Try successively shorter corridors without another length draw.
        let count = self.random.next_int_bound(3)? + 2;
        for sections in (1..=count).rev() {
            let bounds = direction.footprint(at, sections * 5, 0, 0, 2);
            if !self.overlaps(bounds) {
                let rails = self.random.next_int_bound(3)? == 0;
                let spiders = !rails && self.random.next_int_bound(23)? == 0;
                return Ok(Some((
                    bounds,
                    Shape::Corridor {
                        direction,
                        sections,
                        rails,
                        spiders,
                    },
                )));
            }
        }
        Ok(None)
    }

    fn grow(&mut self, at: [i32; 3], dir: Direction, parent: i32) -> Result<Option<Bounds>, Error> {
        if parent > 8
            || at[0].abs_diff(self.room.min[0]) > 80
            || at[2].abs_diff(self.room.min[2]) > 80
        {
            return Ok(None);
        }
        let Some((bounds, shape)) = self.choose(at, dir)? else {
            return Ok(None);
        };
        let depth = parent + 1;
        self.pieces.push(Piece {
            bounds,
            depth,
            shape,
        });
        for i in 0..3 {
            self.bounds.min[i] = self.bounds.min[i].min(bounds.min[i]);
            self.bounds.max[i] = self.bounds.max[i].max(bounds.max[i]);
        }
        match shape {
            Shape::Corridor { .. } => self.corridor(dir, bounds, depth)?,
            Shape::Crossing { upper, .. } => self.crossing(dir, bounds, depth, upper)?,
            Shape::Stairs(_) => {
                let at = dir.exit(bounds, bounds.min[2 - dir.axis()], bounds.min[1]);
                self.grow(at, dir, depth)?;
            }
            Shape::Room => return Err(Error::Field("mineshaft room")),
        }
        Ok(Some(bounds))
    }

    fn crossing(
        &mut self,
        dir: Direction,
        bounds: Bounds,
        depth: i32,
        upper: bool,
    ) -> Result<(), Error> {
        let exit =
            |d: Direction, dy| d.exit(bounds, bounds.min[2 - d.axis()] + 1, bounds.min[1] + dy);
        for d in [North, South, West, East] {
            if d != dir.opposite() {
                self.grow(exit(d, 0), d, depth)?;
            }
        }
        if upper {
            // Top exits have their own visit order. Each successful draw
            // expands a complete branch before drawing for the next exit.
            for d in [North, West, East, South] {
                if self.random.next_bool() {
                    self.grow(exit(d, 4), d, depth)?;
                }
            }
        }
        Ok(())
    }

    fn corridor(&mut self, dir: Direction, bounds: Bounds, depth: i32) -> Result<(), Error> {
        let axis = dir.axis();
        let [left, right] = dir.sides();
        let next = match self.random.next_int_bound(4)? {
            2 => left,
            3 => right,
            _ => dir,
        };
        let across = if next == dir {
            bounds.min[2 - axis]
        } else if matches!(dir, North | West) {
            bounds.min[axis]
        } else {
            bounds.max[axis] - 3
        };
        let y = bounds.min[1] - 1 + self.random.next_int_bound(3)?;
        self.grow(next.exit(bounds, across, y), next, depth)?;
        if depth < 8 {
            // A side branch costs one extra depth level.
            for at in (bounds.min[axis] + 3..=bounds.max[axis] - 3).step_by(5) {
                let side = match self.random.next_int_bound(5)? {
                    0 => left,
                    1 => right,
                    _ => continue,
                };
                self.grow(side.exit(bounds, at, bounds.min[1]), side, depth + 1)?;
            }
        }
        Ok(())
    }
}
