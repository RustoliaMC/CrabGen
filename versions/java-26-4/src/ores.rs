//! Configured ore placement for Java 26.4, including ordered live writes.
//!
//! The caller owns the mutable block neighborhood and the counted stream.
//! Compile the table once, then call [`Ores::place`] from a
//! [`Modifiers::visit`](crate::decoration::Modifiers::visit) callback.
//! No calls to this module reseed or replace the supplied stream.

mod config;
#[cfg(test)]
mod tests;
mod vein;

use crate::decoration::{self, PlacementContext};
use config::{Feature, State};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

/// Failure compiling ore definitions, reading a neighborhood or placing ore.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A cache resource could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A target tag could not be resolved.
    #[error(transparent)]
    Tag(#[from] crate::heightmaps::Error),
    /// The placement chain failed before or between ore attempts.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A field was invalid or had an unsupported type.
    #[error("invalid ore field {0}")]
    Field(&'static str),
    /// The configured feature identifier is absent from this catalog.
    #[error("unknown configured ore feature {0}")]
    Unknown(String),
    /// An input position has insufficient headroom for neighborhood offsets.
    #[error("invalid ore origin {0:?}")]
    Origin(Pos),
    /// A required state was missing.
    #[error("missing block at {0:?} during ore placement")]
    Read(Pos),
    /// A live block ID did not belong to the registry.
    #[error("invalid block state ID {0:?} during ore placement")]
    State(StateId),
    /// A required first available height was missing or malformed.
    #[error("invalid OCEAN_FLOOR_WG at {0:?} during ore placement")]
    Height([i32; 2]),
    /// The caller could not apply a write.
    #[error("could not write ore at {0:?}")]
    Write(Pos),
    /// A bounded Java draw failed.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// A mutable, exclusive placement view for the current decoration pass.
/// Reads must observe preceding writes, including across chunk borders.
pub trait OreWorld: PlacementContext {
    /// Replace the block at an absolute X, Y, Z position.
    ///
    /// # Errors
    ///
    /// Return [`Error::Write`] if the block cannot be updated. An ore
    /// attempt stops on the first error and does not roll back earlier writes.
    fn set_block(&mut self, at: [i32; 3], state: StateId) -> Result<(), Error>;
}

/// Immutable registry of configured ore features and replacement rules.
/// Use one table per verified data cache and corresponding block registry.
#[derive(Debug)]
pub struct Ores {
    features: BTreeMap<String, Feature>,
    states: Box<[State]>,
}

impl Ores {
    /// Check whether a namespaced **configured** feature ID is an ore.
    #[must_use]
    pub fn supports(&self, configured_id: &str) -> bool {
        self.features.contains_key(configured_id)
    }

    /// Run an ore at an absolute X, Y, Z from the modifier chain. Standard
    /// ores report whether any block was written. Scattered ores always
    /// report success, even when the game chooses zero attempts.
    ///
    /// ```no_run
    /// use crabgen_java_26_4::{
    ///     decoration::{Entry, Modifiers},
    ///     ores::{Error, OreWorld, Ores},
    /// };
    /// use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
    ///
    /// fn run_slot(
    ///     ores: &Ores, modifiers: &Modifiers, world: &mut impl OreWorld,
    ///     entry: Entry<'_>, chunk: [i32; 2], random: &mut WorldgenRandom<Xoroshiro>,
    /// ) -> Result<bool, Error> {
    ///     modifiers.visit(entry, chunk, random, world, |world, id, pos, stream| {
    ///         ores.place(world, id, pos, stream)
    ///     })
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and overflowing origins before drawing. Read or
    /// write failures stop placement with earlier writes still applied.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        configured_id: &str,
        at: [i32; 3],
        random: &mut Random,
    ) -> Result<bool, Error> {
        let feature = self
            .features
            .get(configured_id)
            .ok_or_else(|| Error::Unknown(configured_id.to_owned()))?;
        // A size-64 vein extends at most 13 blocks from its origin.
        // Reserve room for adjacent air tests and endpoint rounding too.
        if at
            .iter()
            .any(|v| !(i32::MIN + 16..=i32::MAX - 16).contains(v))
        {
            return Err(Error::Origin(at));
        }
        let mut attempt = Attempt {
            registry: self,
            feature,
            world,
            random,
        };
        if feature.scattered {
            attempt.scatter(at)
        } else {
            attempt.vein(at)
        }
    }
}

struct Attempt<'a, W> {
    registry: &'a Ores,
    feature: &'a Feature,
    world: &'a mut W,
    random: &'a mut Random,
}

impl<W: OreWorld> Attempt<'_, W> {
    fn read(&self, at: Pos) -> Result<State, Error> {
        let id = self.world.block(at).ok_or(Error::Read(at))?;
        self.registry
            .states
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::State(id))
    }

    fn exposed(&self, [x, y, z]: Pos) -> Result<bool, Error> {
        for pos in [
            [x, y - 1, z],
            [x, y + 1, z],
            [x, y, z - 1],
            [x, y, z + 1],
            [x - 1, y, z],
            [x + 1, y, z],
        ] {
            if !(-64..=319).contains(&pos[1]) || self.read(pos)?.air() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn replace(&mut self, at: Pos) -> Result<bool, Error> {
        if !(-64..=319).contains(&at[1]) {
            return Ok(false);
        }
        let old = self.read(at)?;
        let Some(new) = self.feature.replacement(old, at[1]) else {
            return Ok(false);
        };
        let discard = self.feature.discard;
        if discard > 0.0
            && (discard >= 1.0 || self.random.next_float() < discard)
            && self.exposed(at)?
        {
            return Ok(false);
        }
        self.world.set_block(at, new)?;
        Ok(true)
    }

    fn scatter(&mut self, at: Pos) -> Result<bool, Error> {
        let count = self
            .random
            .next_int_bound(i32::from(self.feature.size) + 1)?;
        for i in 0..count {
            let spread = f32::from(u8::try_from(i.min(7)).map_err(|_| Error::Field("scatter"))?);
            let pos = at.map(|origin| {
                let delta = (self.random.next_float() - self.random.next_float()) * spread;
                origin + round_axis(delta)
            });
            self.replace(pos)?;
        }
        Ok(true)
    }
}

// Math.round(float) rounds ties toward positive infinity. Widening before
// adding one half also avoids rounding up the float just below a tie.
#[expect(
    clippy::cast_possible_truncation,
    reason = "bounded Java Math.round(float) integer result"
)]
fn round_axis(value: f32) -> i32 {
    (f64::from(value) + 0.5).floor() as i32
}
