//! Warm ocean coral tree and claw placement in Java Edition 26.4.
//!
//! Call the nested placed feature at each candidate in order. A single
//! attempt shares one counted feature stream and a mutable view of earlier
//! writes, including any coral fans already placed by the block overlay.

#[cfg(test)]
mod tests;

use crate::branches::Branches;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;
const UP: Pos = [0, 1, 0];
const SIDES: [Pos; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

/// A missing coral child, unknown terminal or invalid placement request.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The graph lacks the placed child expected by this terminal.
    #[error("missing coral block placement for {0}")]
    Child(String),
    /// The terminal has no coral algorithm.
    #[error("unknown coral feature {0}")]
    Unknown(String),
    /// Offsets could overflow signed block coordinates.
    #[error("invalid coral origin {0:?}")]
    Origin(Pos),
    /// A bounded random draw failed.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    Tree,
    Claw,
}

/// Compiled mappings from each inline coral terminal to its placed child.
#[derive(Debug)]
pub struct Corals(BTreeMap<String, (Shape, String)>);

impl Corals {
    /// Resolve all coral tree and claw terminals reachable from the graph.
    ///
    /// # Errors
    ///
    /// Rejects a terminal with no placed child.
    pub fn load(graph: &Branches) -> Result<Self, Error> {
        let mut shapes = BTreeMap::new();
        for leaf in graph.terminals() {
            let shape = match leaf.kind {
                "minecraft:coral_tree" => Shape::Tree,
                "minecraft:coral_claw" => Shape::Claw,
                _ => continue,
            };
            let child = leaf.child.ok_or_else(|| Error::Child(leaf.id.into()))?;
            shapes.insert(leaf.id.into(), (shape, child.into()));
        }
        Ok(Self(shapes))
    }

    /// Whether the configured terminal is a supported coral tree or claw.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    /// Grow a coral shape at absolute X, Y, Z. The callback must enter
    /// [`Branches::visit_placed`] with the supplied ID, position and stream.
    /// Return the outcome of the whole child placement to guide growth.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and near-overflow positions. A callback error
    /// stops growth immediately. Discard a partial world before retrying.
    pub fn place<W, E: From<Error>>(
        &self,
        world: &mut W,
        id: &str,
        at: Pos,
        random: &mut Random,
        mut child: impl FnMut(&mut W, &str, Pos, &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E> {
        let (shape, block) = self.0.get(id).ok_or_else(|| Error::Unknown(id.into()))?;
        if at
            .iter()
            .any(|v| !(i32::MIN + 16..=i32::MAX - 16).contains(v))
        {
            return Err(Error::Origin(at).into());
        }
        let visit = |pos, rng: &mut Random| child(world, block, pos, rng);
        match shape {
            Shape::Tree => tree(at, random, visit),
            Shape::Claw => claw(at, random, visit),
        }
    }
}

fn offset([x, y, z]: Pos, [dx, dy, dz]: Pos) -> Pos {
    [x + dx, y + dy, z + dz]
}

fn draw(rng: &mut Random, bound: i32) -> Result<usize, Error> {
    Ok(rng.next_int_bound(bound)?.cast_unsigned() as usize)
}

fn shuffle(rng: &mut Random, sides: &mut [Pos]) -> Result<(), Error> {
    // Both shapes use this descending shuffle, starting with either
    // four horizontal directions or the three possible claw arms.
    for (end, bound) in [(3, 4), (2, 3), (1, 2)] {
        if end < sides.len() {
            sides.swap(end, draw(rng, bound)?);
        }
    }
    Ok(())
}

fn tree<E: From<Error>>(
    mut at: Pos,
    rng: &mut Random,
    mut place: impl FnMut(Pos, &mut Random) -> Result<bool, E>,
) -> Result<bool, E> {
    let length = 1 + draw(rng, 3)?;
    for _ in 0..length {
        // A tree returns true even when the first trunk position failed.
        if !place(at, rng)? {
            return Ok(true);
        }
        at = offset(at, UP);
    }
    let branches = 2 + draw(rng, 3)?;
    let mut sides = SIDES;
    shuffle(rng, &mut sides)?;
    for dir in sides.into_iter().take(branches) {
        let mut pos = offset(at, dir);
        let length = 2 + draw(rng, 5)?;
        let mut vertical = 0;
        for step in 0..length {
            if !place(pos, rng)? {
                break;
            }
            pos = offset(pos, UP);
            vertical += 1;
            if step == 0 || vertical >= 2 && rng.next_float() < 0.25 {
                pos = offset(pos, dir);
                vertical = 0;
            }
        }
    }
    Ok(true)
}

fn claw<E: From<Error>>(
    at: Pos,
    rng: &mut Random,
    mut place: impl FnMut(Pos, &mut Random) -> Result<bool, E>,
) -> Result<bool, E> {
    if !place(at, rng)? {
        return Ok(false);
    }
    let index = draw(rng, 4)?;
    let forward = SIDES[index];
    let arms = 2 + draw(rng, 2)?;
    let mut sides = [forward, SIDES[(index + 1) % 4], SIDES[(index + 3) % 4]];
    shuffle(rng, &mut sides)?;
    for dir in sides.into_iter().take(arms) {
        let mut pos = offset(at, dir);
        let length = 1 + draw(rng, 2)?;
        let (step, reach) = if dir == forward {
            (forward, 2 + draw(rng, 3)?)
        } else {
            pos = offset(pos, UP);
            ([dir, UP][draw(rng, 2)?], 3 + draw(rng, 3)?)
        };
        for _ in 0..length {
            if !place(pos, rng)? {
                break;
            }
            pos = offset(pos, step);
        }
        // The return step runs even after an immediate failed arm.
        pos = offset(offset(pos, step.map(|n| -n)), UP);
        for _ in 0..reach {
            pos = offset(pos, forward);
            if !place(pos, rng)? {
                break;
            }
            if rng.next_float() < 0.25 {
                pos = offset(pos, UP);
            }
        }
    }
    Ok(true)
}
