//! Java 26.4 glow lichen, sculk vein and hanging vine placement.
//!
//! These are the two configured multiface growth features. Sculk patch
//! charge propagation and gameplay spreading are separate operations.

mod config;
mod sculk;
pub(crate) mod support;
#[cfg(test)]
mod tests;

use crate::{
    decoration,
    deposits::{self, DepositWorld},
    heightmaps, ores,
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;
const LICHEN: &str = "minecraft:glow_lichen";
const VEIN: &str = "minecraft:sculk_vein";
const WATERLOGGED: u8 = 1 << 6;

/// Failure to compile or place a multiface growth feature.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required feature or tag could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Required states could not be resolved.
    #[error(transparent)]
    State(#[from] crabgen_data::blocks::Error),
    /// A block tag was invalid.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// Failed to resolve a placement predicate.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// An unsupported ID or configuration was supplied.
    #[error("unsupported multiface growth feature {0}")]
    Feature(String),
    /// The origin lacks room for offsets.
    #[error("invalid multiface origin {0:?}")]
    Origin(Pos),
    /// A live block was unavailable.
    #[error("missing or unknown block during multiface growth at {0:?}")]
    Read(Pos),
    /// A direction index exceeded the supported integer range.
    #[error("invalid multiface direction index")]
    Direction(#[from] std::num::TryFromIntError),
    /// A random bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A block write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// A postprocessing mark could not be recorded.
    #[error(transparent)]
    Mark(#[from] deposits::Error),
}

// Java Direction.values() order. The low bit selects the opposite face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Face(u8);

const DOWN: Face = Face(0);
const UP: Face = Face(1);
const NORTH: Face = Face(2);
const SOUTH: Face = Face(3);
const WEST: Face = Face(4);
const EAST: Face = Face(5);
const FACES: [Face; 6] = [DOWN, UP, NORTH, SOUTH, WEST, EAST];

impl Face {
    fn opposite(self) -> Self {
        Self(self.0 ^ 1)
    }

    fn bit(self) -> u8 {
        1 << self.0
    }

    fn offset(self, [x, y, z]: Pos) -> Pos {
        match self {
            DOWN => [x, y - 1, z],
            UP => [x, y + 1, z],
            NORTH => [x, y, z - 1],
            SOUTH => [x, y, z + 1],
            WEST => [x - 1, y, z],
            _ => [x + 1, y, z],
        }
    }
}

fn shuffled(
    directions: &[Face],
    excluded: Option<Face>,
    random: &mut Random,
) -> Result<impl Iterator<Item = Face> + Clone + use<>, Error> {
    let mut order = FACES;
    let mut len = 0;
    for &face in directions {
        if Some(face) != excluded {
            order[len] = face;
            len += 1;
        }
    }
    for i in (1..len).rev() {
        let j = random.next_int_bound(i32::try_from(i + 1)?)?;
        order.swap(i, usize::try_from(j)?);
    }
    Ok(order.into_iter().take(len))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Air,
    Source,
    Flowing,
    Lichen,
    Vein,
    Sculk,
    Other,
}

impl Kind {
    fn air_or_water(self) -> bool {
        matches!(self, Self::Air | Self::Source | Self::Flowing)
    }
}

#[derive(Debug, Clone, Copy)]
struct State {
    kind: Kind,
    // Six occupied faces, plus bit 6 for source water.
    mask: u8,
    attach: u8,
    full_collision: bool,
    sturdy: u8,
    primary: [bool; 2],
    growth: sculk::Growth,
    vein_target: bool,
    vein_forbidden: bool,
}

impl State {
    fn existing(self, kind: Kind) -> u8 {
        if self.kind == kind {
            self.mask
        } else {
            self.mask & WATERLOGGED
        }
    }
}

#[derive(Debug)]
struct Preset {
    kind: Kind,
    directions: &'static [Face],
    chance: f32,
    variants: [StateId; 128],
}

/// Immutable compiled lookup for two multiface growth presets and hanging vines.
#[derive(Debug)]
pub struct Multiface {
    states: Box<[State]>,
    lichen: Preset,
    sculk: sculk::Rules,
    vein: Preset,
    void_air: StateId,
    vines: [StateId; 5],
}

impl Multiface {
    /// Place a single hanging vine against the first acceptable face.
    /// The origin must be air. The order is up, north, south, west, east.
    /// Only the supporting neighbor's opposite face is tested. This
    /// placement never advances the feature random stream.
    ///
    /// # Errors
    ///
    /// Returns errors for invalid coordinates, missing live state or a
    /// rejected block write. The origin is an absolute block position.
    pub fn vine(&self, world: &mut impl DepositWorld, at: Pos) -> Result<bool, Error> {
        if at
            .iter()
            .any(|v| !(i32::MIN + 1..=i32::MAX - 1).contains(v))
        {
            return Err(Error::Origin(at));
        }
        if self.read(world, at)?.kind != Kind::Air {
            return Ok(false);
        }
        for (face, state) in [UP, NORTH, SOUTH, WEST, EAST].into_iter().zip(self.vines) {
            if self.read(world, face.offset(at))?.attach & face.opposite().bit() != 0 {
                if (-64..320).contains(&at[1]) {
                    world.set_block(at, state)?;
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the ID is a configured multiface growth preset for [`Self::place`].
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        matches!(id, LICHEN | VEIN)
    }

    /// Place one configured growth at absolute X, Y, Z using the live
    /// placement stream. An initial write is followed by a mark. Spreading
    /// reverses that order and may mark the very same position again.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and invalid coordinates. Callback failures abort
    /// the placement. Earlier writes remain visible to the caller.
    pub fn place(
        &self,
        world: &mut impl DepositWorld,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let preset = match id {
            LICHEN => &self.lichen,
            VEIN => &self.vein,
            _ => return Err(Error::Feature(id.to_owned())),
        };
        if at
            .iter()
            .any(|v| !(i32::MIN + 4..=i32::MAX - 4).contains(v))
        {
            return Err(Error::Origin(at));
        }
        let state = self.read(world, at)?;
        if !state.kind.air_or_water() {
            return Ok(false);
        }
        let order = shuffled(preset.directions, None, random)?;
        if self.try_place(world, preset, at, state, order.clone(), random)? {
            return Ok(true);
        }
        for direction in order {
            let faces = shuffled(preset.directions, Some(direction.opposite()), random)?;
            // 26.4 resets the offset from the original position on each
            // retry. A failed probe cannot write or draw, so one suffices.
            let target = direction.offset(at);
            let neighbor = self.read(world, target)?;
            if (neighbor.kind.air_or_water() || neighbor.kind == preset.kind)
                && self.try_place(world, preset, target, neighbor, faces, random)?
            {
                return Ok(true);
            }
        }
        Ok(false)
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

    fn try_place(
        &self,
        world: &mut impl DepositWorld,
        preset: &Preset,
        at: Pos,
        state: State,
        directions: impl Iterator<Item = Face>,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let mask = state.existing(preset.kind);
        for face in directions {
            let support = self.read(world, face.offset(at))?;
            if !support.primary[usize::from(preset.kind == Kind::Vein)] {
                continue;
            }
            // Only the first matching support is considered.
            if mask & face.bit() != 0 || support.attach & face.opposite().bit() == 0 {
                return Ok(false);
            }
            let next = mask | face.bit();
            if (-64..320).contains(&at[1]) {
                world.set_block(at, preset.variants[usize::from(next)])?;
                world.mark_postprocessing(at)?;
            }
            if random.next_float() < preset.chance {
                self.spread(world, preset, at, face, next, random)?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn spread(
        &self,
        world: &mut impl DepositWorld,
        preset: &Preset,
        at: Pos,
        face: Face,
        mask: u8,
        random: &mut Random,
    ) -> Result<(), Error> {
        for side in shuffled(&FACES, None, random)? {
            if side.0 / 2 == face.0 / 2 || mask & side.bit() != 0 {
                continue;
            }
            let next = side.offset(at);
            // Same position, same plane, then around the outside corner.
            for (pos, toward) in [
                (at, side),
                (next, face),
                (face.offset(next), side.opposite()),
            ] {
                if let Some(id) = self.spread_state(world, preset, at, pos, toward)? {
                    if (-64..320).contains(&pos[1]) {
                        world.mark_postprocessing(pos)?;
                        world.set_block(pos, id)?;
                    }
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn spread_state(
        &self,
        world: &impl DepositWorld,
        preset: &Preset,
        source: Pos,
        at: Pos,
        face: Face,
    ) -> Result<Option<StateId>, Error> {
        let state = self.read(world, at)?;
        let vein = preset.kind == Kind::Vein;
        if state.kind != preset.kind
            && !matches!(state.kind, Kind::Air | Kind::Source)
            && !(vein && state.vein_target)
        {
            return Ok(None);
        }
        let mask = state.existing(preset.kind);
        if mask & face.bit() != 0 {
            return Ok(None);
        }
        let support = self.read(world, face.offset(at))?;
        if support.attach & face.opposite().bit() == 0 || (vein && support.vein_forbidden) {
            return Ok(None);
        }
        // A wrapping vein must have an unobstructed path around the corner.
        if vein
            && source
                .iter()
                .zip(at)
                .map(|(a, b)| a.abs_diff(b))
                .sum::<u32>()
                == 2
            && self.read(world, face.opposite().offset(source))?.sturdy & face.bit() != 0
        {
            return Ok(None);
        }
        Ok(Some(preset.variants[usize::from(mask | face.bit())]))
    }
}
