//! Ordered bridge and castle frontiers with independent quota tables.

use super::{
    Bounds, Direction, Door, Error, Generated, LegacyRandom, Piece, Random, RandomSource, Room,
};
use Direction::{East, North, South, West};
use Room::{
    Balcony, Bridge, Corridor, Crossing, Descent, End, Entrance, Garden, Intersection, Junction,
    Left, Right, Stairs, Throne,
};

struct Entry {
    room: Room,
    weight: i32,
    limit: Option<i32>,
}

fn entries(castle: bool) -> Vec<Entry> {
    let weights: &[(Room, i32, Option<i32>)] = if castle {
        &[
            (Corridor, 25, None),
            (Intersection, 15, Some(5)),
            (Right, 5, Some(10)),
            (Left, 5, Some(10)),
            (Descent, 10, Some(3)),
            (Balcony, 7, Some(2)),
            (Garden, 5, Some(2)),
        ]
    } else {
        &[
            (Bridge, 30, None),
            (Crossing, 10, Some(4)),
            (Junction, 10, Some(4)),
            (Stairs, 10, Some(3)),
            (Throne, 5, Some(2)),
            (Entrance, 5, Some(1)),
        ]
    };
    weights
        .iter()
        .map(|&(room, weight, limit)| Entry {
            room,
            weight,
            limit,
        })
        .collect()
}

struct Layout {
    random: Random,
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    previous: Option<Room>,
    tables: [Vec<Entry>; 2],
}

pub(super) fn generate(seed: i64, chunk: [i32; 2]) -> Result<Generated, Error> {
    let [x, z] = chunk;
    let mut random = Random::new(LegacyRandom::new(0));
    random.set_large_feature_seed(seed, x, z);
    let door = Door {
        at: [x * 16 + 2, 64, z * 16 + 2],
        facing: Direction::draw(&mut random)?,
        depth: 0,
    };
    let first = Piece {
        room: Crossing,
        door,
        bounds: door.bounds(Crossing),
        extra: 0,
    };
    let mut layout = Layout {
        random,
        pieces: vec![first],
        pending: Vec::new(),
        previous: None,
        tables: [entries(false), entries(true)],
    };
    layout.expand(first)?;
    while !layout.pending.is_empty() {
        let size = i32::try_from(layout.pending.len()).map_err(|_| Error::Field("frontier"))?;
        let choice = usize::try_from(layout.random.next_int_bound(size)?)
            .map_err(|_| Error::Field("choice"))?;
        let index = layout.pending.remove(choice);
        layout.expand(layout.pieces[index])?;
    }
    layout.finish(chunk)
}

impl Layout {
    fn expand(&mut self, parent: Piece) -> Result<(), Error> {
        let forward = parent.door.facing;
        let (left, right) = match forward {
            North | South => (West, East),
            West | East => (North, South),
        };
        match parent.room {
            Crossing | Junction | Intersection => {
                let (across, up) = if parent.room == Crossing {
                    (8, 3)
                } else if parent.room == Junction {
                    (2, 0)
                } else {
                    (1, 0)
                };
                for side in [forward, left, right] {
                    self.add(parent.exit(side, across, up), parent.room == Intersection)?;
                }
            }
            Bridge => self.add(parent.exit(forward, 1, 3), false)?,
            Stairs => self.add(parent.exit(right, 2, 6), false)?,
            Entrance | Garden => {
                self.add(parent.exit(forward, 5, 3), true)?;
                if parent.room == Garden {
                    self.add(parent.exit(forward, 5, 11), true)?;
                }
            }
            Corridor | Descent => self.add(parent.exit(forward, 1, 0), true)?,
            Right => self.add(parent.exit(right, 1, 0), true)?,
            Left => self.add(parent.exit(left, 1, 0), true)?,
            Balcony => {
                let across = if matches!(forward, West | North) {
                    5
                } else {
                    1
                };
                for side in [left, right] {
                    let castle = self.random.next_int_bound(8)? > 0;
                    self.add(parent.exit(side, across, 0), castle)?;
                }
            }
            Throne | End => (),
        }
        Ok(())
    }

    fn add(&mut self, door: Door, castle: bool) -> Result<(), Error> {
        let start = self.pieces[0].bounds.min;
        if door.at[0].abs_diff(start[0]) > 112 || door.at[2].abs_diff(start[2]) > 112 {
            // A fitting out-of-range cap still consumes its seed, even
            // though the piece is never appended to the builder.
            if self.fit(door, End).is_some() {
                self.random.next_int();
            }
            return Ok(());
        }
        if let Some(piece) = self.choose(door, usize::from(castle))? {
            self.pending.push(self.pieces.len());
            self.pieces.push(piece);
        }
        Ok(())
    }

    fn fit(&self, door: Door, room: Room) -> Option<Bounds> {
        let bounds = door.bounds(room);
        (bounds.min[1] > 10
            && !self.pieces.iter().any(|p| {
                (0..3).all(|i| p.bounds.min[i] <= bounds.max[i] && bounds.min[i] <= p.bounds.max[i])
            }))
        .then_some(bounds)
    }

    fn choose(&mut self, door: Door, table: usize) -> Result<Option<Piece>, Error> {
        if door.depth <= 30 && self.tables[table].iter().any(|e| e.limit.is_some()) {
            let weight = self.tables[table].iter().map(|entry| entry.weight).sum();
            for _ in 0..5 {
                let mut roll = self.random.next_int_bound(weight)?;
                for index in 0..self.tables[table].len() {
                    let entry = &self.tables[table][index];
                    roll -= entry.weight;
                    if roll >= 0 {
                        continue;
                    }
                    let room = entry.room;
                    if self.previous == Some(room) && !matches!(room, Bridge | Corridor | Descent) {
                        break;
                    }
                    // A collision falls through to the next row without
                    // drawing again. A repeated, disallowed room redraws.
                    let Some(bounds) = self.fit(door, room) else {
                        continue;
                    };
                    self.previous = Some(room);
                    if let Some(limit) = &mut self.tables[table][index].limit {
                        *limit -= 1;
                        if *limit == 0 {
                            self.tables[table].remove(index);
                        }
                    }
                    let extra = i32::from(
                        matches!(room, Left | Right) && self.random.next_int_bound(3)? == 0,
                    );
                    return Ok(Some(Piece {
                        room,
                        door,
                        bounds,
                        extra,
                    }));
                }
            }
        }
        Ok(self.fit(door, End).map(|bounds| Piece {
            room: End,
            door,
            bounds,
            extra: self.random.next_int(),
        }))
    }

    fn finish(mut self, chunk: [i32; 2]) -> Result<Generated, Error> {
        let mut bounds = self.pieces[0].bounds;
        for p in &self.pieces[1..] {
            for i in 0..3 {
                bounds.min[i] = bounds.min[i].min(p.bounds.min[i]);
                bounds.max[i] = bounds.max[i].max(p.bounds.max[i]);
            }
        }
        let space = 70 - 48 + 1 - (bounds.max[1] - bounds.min[1] + 1);
        let rise = if space > 1 {
            self.random.next_int_bound(space)?
        } else {
            0
        };
        let shift = 48 + rise - bounds.min[1];
        bounds.min[1] += shift;
        bounds.max[1] += shift;
        let children = self
            .pieces
            .into_iter()
            .map(|piece| piece.tag(shift))
            .collect();
        Ok(Generated::new(
            chunk,
            "minecraft:fortress".into(),
            bounds,
            children,
        ))
    }
}
