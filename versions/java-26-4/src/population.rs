//! Initial Overworld creature placement for Java 26.4.
//!
//! Group selection and walking use a fresh counted legacy stream per chunk.
//! A [`PopulationWorld`] applies live terrain and species rules, owns any
//! separate random sources and handles accepted entities. This phase does
//! not advance the game clock.
//!
//! ```no_run
//! use crabgen_data::DataPack;
//! use crabgen_java_26_4::population::{Population, PopulationWorld, Summary};
//!
//! fn generate(world: &mut impl PopulationWorld) -> Result<Summary,Box<dyn std::error::Error>> {
//!     let data = DataPack::open("test/runs/data-dev/26.4")?;
//!     let population = Population::load(&data)?;
//!     Ok(population.populate(world, 12345, [-1, 0])?)
//! }
//! ```

mod config;
mod creature;
#[cfg(test)]
mod tests;

use crate::decoration::{HeightSource, PlacementContext};
use config::Profile;
use crabgen_data::DataPack;
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
pub use creature::Creature;
use std::collections::BTreeMap;

type Random = WorldgenRandom<LegacyRandom>;
type Pos = [i32; 3];
type Column = [i32; 2];

/// An unsupported biome definition, missing world data or failed spawn operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The cache could not supply a required file.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A bounded draw rejected its bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A biome or creature field was absent or malformed.
    #[error("invalid population field {0}")]
    Field(&'static str),
    /// A creature definition was outside the 26.4 Overworld profile.
    #[error("unsupported world generation creature {0}")]
    Creature(String),
    /// A chunk position would overflow block coordinates.
    #[error("invalid population chunk {0:?}")]
    Chunk(Column),
    /// The upper corner biome was unavailable or unrecognized.
    #[error("unresolved population biome at {0:?}")]
    Biome(Pos),
    /// A heightmap value was unavailable or out of range.
    #[error("invalid population height at {0:?}")]
    Height(Column),
    /// The block below the heightmap could not be inspected.
    #[error("missing pathfinding state at {0:?}")]
    Path(Pos),
    /// A pre-creation check could not be performed.
    #[error("failed to screen population attempt at {0:?}")]
    Screen(Pos),
    /// The caller could not finish processing an inhabitant.
    #[error("failed to process inhabitant at {0:?}")]
    Spawn(Pos),
}

/// A creature group before any individual is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// Zero-based group number in this chunk, including unsuccessful groups.
    pub index: u64,
    /// Creature selected by the weighted biome table.
    pub creature: Creature,
    /// Number of members requested before retries.
    pub size: u8,
    /// Initial absolute X/Z used when a walk leaves the chunk.
    pub anchor: Column,
}

/// Bounds for the world's collision test, in absolute block units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Minimum X, Y, Z.
    pub min: [f64; 3],
    /// Maximum X, Y, Z.
    pub max: [f64; 3],
}

/// One attempt, before collision tests, spawn rules and entity creation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    /// Shared group identity. Reset the species' group data on a new index.
    pub group: Group,
    /// Zero-based member index, including previously failed members.
    pub member: u8,
    /// Zero-based attempt number for this member, from zero through three.
    pub attempt: u8,
    /// Earlier successful members in this group.
    pub accepted: u8,
    /// Ground-adjusted X/Y/Z used for the initial position check.
    pub block: Pos,
    /// Width-clamped X/Y/Z used to position the entity.
    pub position: [f64; 3],
    /// Floored clamped position used for the placement rule check.
    pub rule_block: Pos,
    /// Spawn collision bounds at the clamped position.
    pub bounds: Bounds,
    /// Counted decoration and placement draws consumed before screening.
    pub draws: i32,
}

/// Outcome before the yaw draw. The two failure cases advance differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The initial spawn position was invalid. Walk before the next attempt.
    Blocked,
    /// Collision, a placement rule or entity creation failed. Stay in place.
    Retry,
    /// An entity was created. Draw yaw and request the final spawn checks.
    Ready,
}

/// Request to check, initialize and place one creature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inhabitant {
    /// The candidate accepted by the screening phase.
    pub candidate: Candidate,
    /// Rotation in degrees as supplied to the entity before final checks.
    pub yaw: f32,
}

/// Live view and species-specific operations for one population pass.
///
/// The placement stream remains private. Entity decisions requiring other
/// random sources must use the world's region, level or entity source.
pub trait PopulationWorld: PlacementContext {
    /// The current spawn-mobs game rule. The default Overworld enables it.
    fn spawn_mobs(&self) -> bool {
        true
    }

    /// Whether this state is pathfindable for land movement. Called below
    /// the heightmap for creatures with the on-ground placement type.
    ///
    /// # Errors
    ///
    /// Return [`Error::Path`] for unavailable terrain.
    fn land_pathfindable(&self, at: Pos) -> Result<bool, Error>;

    /// Check the initial block, collision bounds, placement rules and
    /// ability to create a mob in that order. Use [`Screen`] for rejections.
    ///
    /// # Errors
    ///
    /// Return [`Error::Screen`] if a required operation is unavailable.
    fn screen(&mut self, candidate: Candidate) -> Result<Screen, Error>;

    /// Apply final entity checks, then finalize with the current group's
    /// data and add the entity with passengers. Return true for success.
    ///
    /// # Errors
    ///
    /// Return [`Error::Spawn`] when processing fails unexpectedly.
    fn spawn(&mut self, request: Inhabitant) -> Result<bool, Error>;
}

/// Counts for one completed population pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// Number of selected groups.
    pub groups: u64,
    /// Total requested members across all selected groups.
    pub members: u64,
    /// All placement attempts including blocked and retried positions.
    pub attempts: u64,
    /// Attempts reaching the final entity checks.
    pub requests: u64,
    /// Successful additions reported by the world.
    pub accepted: u64,
    /// Draw count including decoration seeding, excluding external sources.
    pub draws: i32,
}

/// Immutable initial population profiles for the normal 26.4 Overworld.
#[derive(Debug)]
pub struct Population {
    profiles: BTreeMap<String, Profile>,
}

impl Population {
    /// Resolve each biome's initial creature list and generation chance.
    ///
    /// # Errors
    ///
    /// Fails on missing or unsupported biome, weight, creature or count data.
    pub fn load(data: &DataPack) -> Result<Self, Error> {
        Ok(Self {
            profiles: config::profiles(data)?,
        })
    }

    /// Attempt initial population in a finished Overworld chunk. The chunk
    /// coordinate is X/Z. Callback coordinates are absolute block units.
    ///
    /// # Errors
    ///
    /// Fails on coordinate overflow, missing live data or callback errors.
    /// Earlier additions remain visible to the caller.
    pub fn populate(
        &self,
        world: &mut impl PopulationWorld,
        seed: i64,
        chunk: Column,
    ) -> Result<Summary, Error> {
        self.run(world, seed, chunk, &mut Random::new(LegacyRandom::new(0)))
    }

    fn run(
        &self,
        world: &mut impl PopulationWorld,
        seed: i64,
        chunk: Column,
        random: &mut Random,
    ) -> Result<Summary, Error> {
        let start = chunk.map(|v| {
            v.checked_mul(16)
                .filter(|&n| (i32::MIN + 4..=i32::MAX - 19).contains(&n))
        });
        let [Some(x), Some(z)] = start else {
            return Err(Error::Chunk(chunk));
        };
        random.set_decoration_seed(seed, x, z);
        let mut summary = Summary::default();
        if world.spawn_mobs() {
            let at = [x, 319, z];
            let profile = world
                .biome(at)
                .and_then(|id| self.profiles.get(id))
                .ok_or(Error::Biome(at))?;
            while !profile.entries.is_empty() && random.next_float() < profile.probability {
                let group = profile.draw(random, summary.groups, [x, z])?;
                summary.groups += 1;
                summary.members += u64::from(group.size);
                attempt_group(world, random, [x, z], group, &mut summary)?;
            }
        }
        summary.draws = random.count();
        Ok(summary)
    }
}

fn attempt_group(
    world: &mut impl PopulationWorld,
    random: &mut Random,
    min: Column,
    group: Group,
    summary: &mut Summary,
) -> Result<(), Error> {
    let mut column = group.anchor;
    let mut accepted = 0;
    for member in 0..group.size {
        for attempt in 0..4 {
            let progress = Progress {
                member,
                attempt,
                accepted,
                draws: random.count(),
            };
            let candidate = group.candidate(world, min, column, progress)?;
            summary.attempts += 1;
            let placed = match world.screen(candidate)? {
                Screen::Retry => continue,
                Screen::Blocked => false,
                Screen::Ready => {
                    summary.requests += 1;
                    let yaw = random.next_float() * 360.0;
                    world.spawn(Inhabitant { candidate, yaw })?
                }
            };
            // Even the final successful member consumes the walk draws.
            column = walk(random, min, column, group.anchor)?;
            if placed {
                summary.accepted += 1;
                accepted += 1;
                break;
            }
        }
    }
    Ok(())
}

fn walk(
    random: &mut Random,
    min: Column,
    mut base: Column,
    anchor: Column,
) -> Result<Column, Error> {
    loop {
        let mut step = || -> Result<i32, InvalidBound> {
            Ok(random.next_int_bound(5)? - random.next_int_bound(5)?)
        };
        let position = [base[0] + step()?, base[1] + step()?];
        if (0..2).all(|i| (min[i]..=min[i] + 15).contains(&position[i])) {
            return Ok(position);
        }
        base = anchor;
    }
}

struct Progress {
    member: u8,
    attempt: u8,
    accepted: u8,
    draws: i32,
}

impl Group {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped coordinates lie inside a validated chunk"
    )]
    fn candidate(
        self,
        world: &impl PopulationWorld,
        min: Column,
        [x, z]: Column,
        Progress {
            member,
            attempt,
            accepted,
            draws,
        }: Progress,
    ) -> Result<Candidate, Error> {
        let source = HeightSource::Live(self.creature.heightmap());
        let mut y = world
            .height(source, [x, z])
            .filter(|n| (-64..=320).contains(n))
            .ok_or(Error::Height([x, z]))?;
        if self.creature.on_ground() && world.land_pathfindable([x, y - 1, z])? {
            y -= 1;
        }
        let width = f64::from(self.creature.width());
        let limit = |v: i32, start: i32| {
            f64::from(v).clamp(f64::from(start) + width, f64::from(start) + 16.0 - width)
        };
        let cx = limit(x, min[0]);
        let cz = limit(z, min[1]);
        let cy = f64::from(y);
        let radius = width / 2.0;
        Ok(Candidate {
            group: self,
            member,
            attempt,
            accepted,
            draws,
            block: [x, y, z],
            position: [cx, cy, cz],
            rule_block: [cx.floor() as i32, y, cz.floor() as i32],
            bounds: Bounds {
                min: [cx - radius, cy, cz - radius],
                max: [
                    cx + radius,
                    cy + f64::from(self.creature.height()),
                    cz + radius,
                ],
            },
        })
    }
}
