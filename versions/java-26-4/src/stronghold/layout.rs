//! Replay candidate selection, pending children and portal retries.

use super::{
    Bounds, Error, Generated, Random, RandomSource,
    geometry::{Direction, Door, Kind, Piece},
};
use Kind::{
    Chest, Crossing, Filler, Five, Left, Library, Portal, Prison, Right, Stairs, Start, Straight,
    StraightStairs,
};
use crabgen_worldgen::random::LegacyRandom;

#[derive(Clone, Copy)]
struct Entry {
    kind: Kind,
    weight: i32,
    remaining: Option<i32>,
}

fn choices() -> Vec<Entry> {
    [
        (Straight, 40, None),
        (Prison, 5, Some(5)),
        (Left, 20, None),
        (Right, 20, None),
        (Crossing, 10, Some(6)),
        (StraightStairs, 5, Some(5)),
        (Stairs, 5, Some(5)),
        (Five, 5, Some(4)),
        (Chest, 5, Some(4)),
        (Library, 10, Some(2)),
        (Portal, 20, Some(1)),
    ]
    .into_iter()
    .map(|(kind, weight, remaining)| Entry {
        kind,
        weight,
        remaining,
    })
    .collect()
}

struct Layout {
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    previous: Option<Kind>,
    entries: Vec<Entry>,
    random: Random,
}

pub(super) fn generate(seed: i64, chunk: [i32; 2]) -> Result<Generated, Error> {
    generate_at(seed, chunk, -64, 63)
}

pub(super) fn generate_at(
    seed: i64,
    chunk: [i32; 2],
    min_y: i32,
    sea_level: i32,
) -> Result<Generated, Error> {
    let mut attempt = seed;
    loop {
        let mut layout = Layout::new(attempt, chunk)?;
        layout.expand(0)?;
        while !layout.pending.is_empty() {
            let bound = i32::try_from(layout.pending.len()).map_err(|_| Error::Field("pending"))?;
            let pick = usize::try_from(layout.random.next_int_bound(bound)?)
                .map_err(|_| Error::Field("pending"))?;
            let index = layout.pending.remove(pick);
            layout.expand(index)?;
        }
        if layout.pieces.iter().any(|piece| piece.kind == Portal) {
            return layout.finish(chunk, min_y, sea_level);
        }
        // A failed attempt cannot affect the next stream; increment the
        // world seed and reset the entire piece selection state.
        attempt = attempt.wrapping_add(1);
    }
}

impl Layout {
    fn new(seed: i64, [x, z]: [i32; 2]) -> Result<Self, Error> {
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(seed, x, z);
        let entrance = Door {
            at: [x * 16 + 2, 64, z * 16 + 2],
            facing: Direction::draw(&mut random)?,
            depth: 0,
        };
        let start = Piece::new(Start, entrance, entrance.bounds(Start), &mut random)?;
        Ok(Self {
            pieces: vec![start],
            pending: Vec::new(),
            previous: None,
            entries: choices(),
            random,
        })
    }

    fn expand(&mut self, index: usize) -> Result<(), Error> {
        let base = self.pieces[0].bounds.min;
        for exit in self.pieces[index].exits() {
            if exit.depth > 51
                || exit.at[0].abs_diff(base[0]) > 112
                || exit.at[2].abs_diff(base[2]) > 112
            {
                continue;
            }
            if let Some(piece) = self.choose(exit)? {
                self.pending.push(self.pieces.len());
                self.pieces.push(piece);
            }
        }
        Ok(())
    }

    fn choose(&mut self, exit: Door) -> Result<Option<Piece>, Error> {
        if !self.entries.iter().any(|entry| entry.remaining.is_some()) {
            return Ok(None);
        }
        // The forced crossing doesn't consume a quota or set the previous
        // weighted choice.
        if exit.depth == 1
            && let Some(area) = exit.fit(Five, &self.pieces)
        {
            return Ok(Some(Piece::new(Five, exit, area, &mut self.random)?));
        }
        let total = self.entries.iter().map(|entry| entry.weight).sum();
        for _ in 0..5 {
            let mut draw = self.random.next_int_bound(total)?;
            for index in 0..self.entries.len() {
                let entry = &mut self.entries[index];
                draw -= entry.weight;
                if draw >= 0 {
                    continue;
                }
                let kind = entry.kind;
                if self.previous == Some(kind)
                    || (kind == Library && exit.depth <= 4)
                    || (kind == Portal && exit.depth <= 5)
                {
                    break;
                }
                // A collision falls through to the next entry on this
                // same draw. A repeated or depth-gated type redraws.
                let Some(area) = exit.fit(kind, &self.pieces) else {
                    continue;
                };
                self.previous = Some(kind);
                if let Some(left) = &mut entry.remaining {
                    *left -= 1;
                    if *left == 0 {
                        self.entries.remove(index);
                    }
                }
                return Ok(Some(Piece::new(kind, exit, area, &mut self.random)?));
            }
        }
        exit.fit(Filler, &self.pieces)
            .map(|area| Piece::new(Filler, exit, area, &mut self.random))
            .transpose()
    }

    fn finish(mut self, chunk: [i32; 2], min_y: i32, sea_level: i32) -> Result<Generated, Error> {
        let mut bounds = self.pieces[0].bounds;
        for piece in &self.pieces[1..] {
            for i in 0..3 {
                bounds.min[i] = bounds.min[i].min(piece.bounds.min[i]);
                bounds.max[i] = bounds.max[i].max(piece.bounds.max[i]);
            }
        }
        let mut top = bounds.max[1] - bounds.min[1] + 1 + min_y + 1;
        let limit = sea_level - 10;
        if top < limit {
            top += self.random.next_int_bound(limit - top)?;
        }
        let shift = top - bounds.max[1];
        let pieces = self.pieces.into_iter().map(|p| p.tag(shift)).collect();
        bounds.min[1] += shift;
        bounds.max[1] += shift;
        let adjusted = Bounds {
            min: bounds.min.map(|v| v - 12),
            max: bounds.max.map(|v| v + 12),
        };
        Ok(Generated::new(
            chunk,
            "minecraft:stronghold".into(),
            adjusted,
            pieces,
        ))
    }
}
