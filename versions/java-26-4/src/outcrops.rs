//! Java 26.4 forest rocks and ice spikes on a live normal Overworld surface.
//! Each feature starts from the supplied heightmap position. Their searches
//! differ when a layer of leaves or water covers the intended substrate.

#[cfg(test)]
mod tests;

use crate::{
    heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;
const ROCK: &str = "minecraft:forest_rock";
const SPIKE: &str = "minecraft:ice_spike";

/// Errors while binding the surface definitions or applying a placement.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Failed to load a configured definition.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Missing block state.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// The pinned tags could not be resolved.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// The configured ID or definition differs from the stock profile.
    #[error("unsupported outcrop {0}")]
    Feature(String),
    /// Origin outside the supported height or without space for horizontal offsets.
    #[error("invalid outcrop origin {0:?}")]
    Origin(Pos),
    /// A required block is absent from the neighborhood.
    #[error("missing outcrop state at {0:?}")]
    Read(Pos),
    /// Invalid random range.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The neighborhood rejected a placement.
    #[error(transparent)]
    Write(#[from] ores::Error),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Material {
    Air,
    Snow,
    Ice,
    Replaceable,
    Other,
}
#[derive(Clone, Copy, Debug)]
struct State {
    material: Material,
    supports_rock: bool,
}

impl State {
    fn replaceable(self) -> bool {
        matches!(
            self.material,
            Material::Air | Material::Snow | Material::Replaceable
        )
    }
}

/// Compiled Overworld rules for three-lobed boulders and packed ice spires.
#[derive(Debug)]
pub struct Outcrops {
    states: Box<[State]>,
    mossy: StateId,
    packed: StateId,
}

impl Outcrops {
    /// Validate both stock definitions and index their predicates by state.
    ///
    /// # Errors
    ///
    /// Propagates missing registry data and incompatible definitions.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let rock = data.worldgen("feature", ROCK)?;
        if rock["type"] != "minecraft:block_blob"
            || rock["state"] != "minecraft:mossy_cobblestone"
            || rock["can_place_on"]["type"] != "minecraft:matching_block_tag"
            || rock["can_place_on"]["tag"] != "minecraft:forest_rock_can_place_on"
        {
            return Err(Error::Feature(ROCK.into()));
        }
        let spike = data.worldgen("feature", SPIKE)?;
        if spike["type"] != "minecraft:spike"
            || spike["state"] != "minecraft:packed_ice"
            || spike["can_place_on"]["type"] != "minecraft:matching_blocks"
            || spike["can_place_on"]["blocks"] != "minecraft:snow_block"
            || spike["can_replace"]["type"] != "minecraft:matching_block_tag"
            || spike["can_replace"]["tag"] != "minecraft:ice_spike_replaceable"
        {
            return Err(Error::Feature(SPIKE.into()));
        }
        let supports = heightmaps::tag(data, blocks, "forest_rock_can_place_on")?;
        let replace = heightmaps::tag(data, blocks, "ice_spike_replaceable")?;
        let air = heightmaps::tag(data, blocks, "air")?;
        let mut states = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let name = blocks
                .state(StateId::new(n))
                .ok_or(crabgen_data::blocks::Error::InvalidReport)?
                .name();
            states.push(State {
                material: match name {
                    "minecraft:snow_block" => Material::Snow,
                    "minecraft:packed_ice" => Material::Ice,
                    _ if air.contains(name) => Material::Air,
                    _ if replace.contains(name) => Material::Replaceable,
                    _ => Material::Other,
                },
                supports_rock: supports.contains(name),
            });
        }
        Ok(Self {
            states: states.into_boxed_slice(),
            mossy: crate::feature_values::state(blocks, &rock["state"])?,
            packed: crate::feature_values::state(blocks, &spike["state"])?,
        })
    }

    /// Place one configured outcrop at absolute XYZ, including all repeated writes.
    /// The origin may be one block above build height.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs, invalid origins and missing or rejected blocks.
    /// Discard partially modified output after a failure.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        id: &str,
        at @ [x, y, z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let safe = i32::MIN + 4..=i32::MAX - 4;
        if !safe.contains(&x) || !safe.contains(&z) || !(-64..=320).contains(&y) {
            return Err(Error::Origin(at));
        }
        match id {
            ROCK => self.rock(world, at, random),
            SPIKE => self.spike(world, at, random),
            _ => Err(Error::Feature(id.into())),
        }
    }

    fn read(&self, world: &impl OreWorld, at: Pos) -> Result<State, Error> {
        if !(-64..320).contains(&at[1]) {
            return Ok(State {
                material: Material::Air,
                supports_rock: false,
            });
        }
        let id = world.block(at).ok_or(Error::Read(at))?;
        self.states
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(at))
    }

    fn rock(
        &self,
        world: &mut impl OreWorld,
        [mut x, mut y, mut z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        while y > -61 && !self.read(world, [x, y - 1, z])?.supports_rock {
            y -= 1;
        }
        if y <= -61 {
            return Ok(false);
        }
        for _ in 0..3 {
            let width = random.next_int_bound(2)?;
            let height = random.next_int_bound(2)?;
            let depth = random.next_int_bound(2)?;
            // The squared radius (0.5 + 0.333 * sum)^2 admits integer
            // distances squared up to 0, 0, 1 or 2 for sums 0 through 3.
            let limit = (width + height + depth - 1).max(0);
            for dz in -depth..=depth {
                for dy in -height..=height {
                    for dx in -width..=width {
                        if dx * dx + dy * dy + dz * dz <= limit && (-64..320).contains(&(y + dy)) {
                            world.set_block([x + dx, y + dy, z + dz], self.mossy)?;
                        }
                    }
                }
            }
            x += random.next_int_bound(2)? - 1;
            y -= random.next_int_bound(2)?;
            z += random.next_int_bound(2)? - 1;
        }
        Ok(true)
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "26.4 uses float radii and a ceiling on offsets bounded by ten"
    )]
    fn spike(
        &self,
        world: &mut impl OreWorld,
        [x, mut y, z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        while y > -62 && self.read(world, [x, y, z])?.material == Material::Air {
            y -= 1;
        }
        if self.read(world, [x, y, z])?.material != Material::Snow {
            return Ok(false);
        }
        y += random.next_int_bound(4)?;
        let height = random.next_int_bound(4)? + 7;
        let base = height / 4 + random.next_int_bound(2)?;
        if base > 1 && random.next_int_bound(60)? == 0 {
            y += 10 + random.next_int_bound(30)?;
        }
        for dy in 0..height {
            let radius = (1.0 - dy as f32 / height as f32) * base as f32;
            let edge = radius.ceil() as i32;
            for dx in -edge..=edge {
                let ax = dx.abs() as f32 - 0.25;
                for dz in -edge..=edge {
                    let az = dz.abs() as f32 - 0.25;
                    if (dx != 0 || dz != 0) && ax * ax + az * az > radius * radius {
                        continue;
                    }
                    if (dx.abs() == edge || dz.abs() == edge) && random.next_float() > 0.75 {
                        continue;
                    }
                    self.ice(world, [x + dx, y + dy, z + dz])?;
                    if dy > 0 && edge > 1 {
                        self.ice(world, [x + dx, y - dy, z + dz])?;
                    }
                }
            }
        }
        self.roots(world, [x, y, z], (base - 1).clamp(0, 1), random)?;
        Ok(true)
    }

    fn ice(&self, world: &mut impl OreWorld, at: Pos) -> Result<(), Error> {
        if (-64..320).contains(&at[1]) && self.read(world, at)?.replaceable() {
            world.set_block(at, self.packed)?;
        }
        Ok(())
    }

    fn roots(
        &self,
        world: &mut impl OreWorld,
        [x, y, z]: Pos,
        size: i32,
        random: &mut Random,
    ) -> Result<(), Error> {
        for dx in -size..=size {
            for dz in -size..=size {
                let mut next = if dx.abs() == 1 && dz.abs() == 1 {
                    random.next_int_bound(5)?
                } else {
                    50
                };
                let mut at = [x + dx, y - 1, z + dz];
                while at[1] > 50 {
                    let state = self.read(world, at)?;
                    if !state.replaceable() && state.material != Material::Ice {
                        break;
                    }
                    if at[1] < 320 {
                        world.set_block(at, self.packed)?;
                    }
                    at[1] -= 1;
                    next -= 1;
                    if next <= 0 {
                        at[1] -= 1 + random.next_int_bound(5)?;
                        next = random.next_int_bound(5)?;
                    }
                }
            }
        }
        Ok(())
    }
}
