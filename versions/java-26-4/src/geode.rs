//! The stock 26.4 Overworld amethyst geode configured feature.
//!
//! World-seeded noise and the counted placement stream are separate.
//! Keep writes visible to subsequent shell, crack and crystal checks.

mod config;
mod shape;
#[cfg(test)]
mod tests;

use crate::{
    decoration,
    deposits::{self, DepositWorld, Fluid},
    heightmaps, ores,
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::{
    noise::{NoiseError, NormalNoise},
    random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro},
};
use shape::{Layer, Shape};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Failure to compile or place an amethyst geode.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing cache file.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Unknown block or properties.
    #[error(transparent)]
    State(#[from] crabgen_data::blocks::Error),
    /// Missing or invalid tag.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// Unsupported feature settings.
    #[error("invalid 26.4 amethyst geode field {0}")]
    Field(&'static str),
    /// Failed to initialize the world-seeded noise.
    #[error(transparent)]
    Noise(#[from] NoiseError),
    /// Placement chain error.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A random bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The origin lacks room for the feature and neighbor queries.
    #[error("invalid amethyst geode origin {0:?}")]
    Origin(Pos),
    /// Live block data was missing or invalid.
    #[error("missing or unknown amethyst geode block at {0:?}")]
    Read(Pos),
    /// A block write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// A crack's neighboring fluid tick could not be recorded.
    #[error(transparent)]
    Tick(#[from] deposits::Error),
}

// Direction.values() order also indexes the oriented placement states.
const DIRECTIONS: [(&str, Pos); 6] = [
    ("down", [0, -1, 0]),
    ("up", [0, 1, 0]),
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
];

fn neighbors([x, y, z]: Pos) -> impl Iterator<Item = Pos> {
    DIRECTIONS
        .map(|(_, [dx, dy, dz])| [x + dx, y + dy, z + dz])
        .into_iter()
}

#[derive(Debug, Clone, Copy)]
struct State {
    invalid: bool,
    protected: bool,
    fluid: Option<Fluid>,
    // A cluster may replace air or full water. Only source water sets
    // the waterlogged flag. Falling water can be full without being a source.
    waterlogged: Option<bool>,
}

#[derive(Debug)]
struct Materials {
    filling: StateId,
    alternate: StateId,
    inner: StateId,
    middle: StateId,
    outer: StateId,
    placements: [[[StateId; 2]; 6]; 4],
}

/// The seeded geode noise and material rules. Reuse within one world.
#[derive(Debug)]
pub struct Geode {
    noise: NormalNoise,
    states: Box<[State]>,
    materials: Materials,
    void_air: StateId,
    invalid_limit: i32,
    wall: [i32; 2],
    crack_chance: f64,
    alternate_chance: f64,
}

impl Geode {
    /// Place one configured feature at absolute block X, Y, Z. Supply the
    /// live neighborhood and counted stream from the modifier traversal.
    /// Returns false on too many invalid distribution points, before writes.
    ///
    /// # Errors
    ///
    /// Rejects invalid coordinates and aborts on any failed read or callback.
    /// Earlier writes remain visible to the caller.
    pub fn place(
        &self,
        world: &mut impl DepositWorld,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if at
            .iter()
            .any(|v| !(i32::MIN + 17..=i32::MAX - 20).contains(v))
        {
            return Err(Error::Origin(at));
        }
        let Some(shape) = Shape::draw(self, world, at, random)? else {
            return Ok(false);
        };
        let mut crystals = Vec::new();
        for (pos, layer) in shape.layers(&self.noise, at) {
            let state = match layer {
                Layer::Filling => self.materials.filling,
                Layer::Crack => {
                    self.replace(world, pos, self.materials.filling)?;
                    for neighbor in neighbors(pos) {
                        if let Some(fluid) = self.read(world, neighbor)?.fluid {
                            world.schedule_fluid_tick(neighbor, fluid, 0)?;
                        }
                    }
                    continue;
                }
                Layer::Inner => {
                    let alternate = f64::from(random.next_float()) < self.alternate_chance;
                    let state = if alternate {
                        self.materials.alternate
                    } else {
                        self.materials.inner
                    };
                    self.replace(world, pos, state)?;
                    // The stock placement check requires an alternate block
                    // selection, even if protection prevented its write.
                    if alternate && f64::from(random.next_float()) < 0.35 {
                        crystals.push(pos);
                    }
                    continue;
                }
                Layer::Middle => self.materials.middle,
                Layer::Outer => self.materials.outer,
            };
            self.replace(world, pos, state)?;
        }
        for pos in crystals {
            self.crystal(world, pos, random)?;
        }
        Ok(true)
    }

    fn crystal(
        &self,
        world: &mut impl DepositWorld,
        pos: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        // One bud or cluster choice per site, even when no direction fits.
        let kind = random.next_int_bound(4)?.cast_unsigned() as usize;
        let oriented = &self.materials.placements[kind];
        for (states, neighbor) in oriented.iter().zip(neighbors(pos)) {
            let target = self.read(world, neighbor)?;
            if let Some(waterlogged) = target.waterlogged {
                self.replace(world, neighbor, states[usize::from(waterlogged)])?;
                break;
            }
        }
        Ok(())
    }

    fn read(&self, world: &impl DepositWorld, at: Pos) -> Result<State, Error> {
        let id = if (-64..320).contains(&at[1]) {
            world.block(at).ok_or(Error::Read(at))?
        } else {
            self.void_air
        };
        self.states
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(at))
    }

    fn replace(&self, world: &mut impl DepositWorld, at: Pos, state: StateId) -> Result<(), Error> {
        if (-64..320).contains(&at[1]) && !self.read(world, at)?.protected {
            world.set_block(at, state)?;
        }
        Ok(())
    }
}
