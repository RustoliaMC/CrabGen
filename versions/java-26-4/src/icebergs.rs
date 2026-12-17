//! Normal 26.4 Overworld packed or blue icebergs and underwater blue ice.
//!
//! These configured features operate on the live decoration neighborhood.
//! They are distinct from the frozen-ocean terrain extension.

mod berg;
mod geometry;
#[cfg(test)]
mod tests;

use crate::{
    decoration, heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;
const SEA_LEVEL: i32 = 63;
const PACKED: &str = "minecraft:iceberg_packed";
const BLUE: &str = "minecraft:iceberg_blue";
const PATCH: &str = "minecraft:blue_ice";

/// Failure to resolve or place a frozen-ocean feature.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Required local cache resource not available.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A material could not be resolved.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// A required tag is missing.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// The placed feature chain failed.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A configured feature is unknown or unsupported.
    #[error("unsupported frozen-ocean feature {0}")]
    Feature(String),
    /// Origin lacks room for feature offsets.
    #[error("invalid frozen-ocean origin {0:?}")]
    Origin(Pos),
    /// A block was missing or invalid.
    #[error("missing or unknown frozen-ocean state at {0:?}")]
    Read(Pos),
    /// A random bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The neighborhood rejected a block write.
    #[error(transparent)]
    Write(#[from] ores::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Material {
    Air,
    Water,
    Ice,
    Packed,
    Blue,
    SnowBlock,
    Snow,
    Other,
}

impl Material {
    fn iceberg(self) -> bool {
        matches!(self, Self::Packed | Self::Blue | Self::SnowBlock)
    }
}

/// Immutable material lookup and feature definitions.
#[derive(Debug)]
pub struct Icebergs {
    materials: Box<[Material]>,
    air: StateId,
    water: StateId,
    packed: StateId,
    blue: StateId,
    snow: StateId,
}

impl Icebergs {
    /// Resolve the three stock definitions from one verified cache.
    ///
    /// # Errors
    ///
    /// Fails for missing or unsupported feature, tag or state data.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        for (name, state) in [
            (PACKED, "minecraft:packed_ice"),
            (BLUE, "minecraft:blue_ice"),
        ] {
            let spec = data.worldgen("feature", name)?;
            if spec["type"] != "minecraft:iceberg" || spec["state"] != state {
                return Err(Error::Feature(name.to_owned()));
            }
        }
        if data.worldgen("feature", PATCH)?["type"] != PATCH {
            return Err(Error::Feature(PATCH.to_owned()));
        }
        let air = heightmaps::tag(data, blocks, "air")?;
        let mut materials = Vec::with_capacity(blocks.state_count());
        for number in (0..=u16::MAX).take(blocks.state_count()) {
            let block = blocks
                .state(StateId::new(number))
                .ok_or(crabgen_data::blocks::Error::InvalidReport)?;
            materials.push(match block.name() {
                "minecraft:water" => Material::Water,
                "minecraft:ice" => Material::Ice,
                "minecraft:packed_ice" => Material::Packed,
                "minecraft:blue_ice" => Material::Blue,
                "minecraft:snow_block" => Material::SnowBlock,
                "minecraft:snow" => Material::Snow,
                name if air.contains(name) => Material::Air,
                _ => Material::Other,
            });
        }
        let block = |name| blocks.state_id(name, std::iter::empty::<(&str, &str)>());
        Ok(Self {
            materials: materials.into_boxed_slice(),
            air: block("air")?,
            water: block("water")?,
            packed: block("packed_ice")?,
            blue: block("blue_ice")?,
            snow: block("snow_block")?,
        })
    }

    /// Whether the provided namespaced configured feature ID is supported.
    #[must_use]
    pub fn supports(&self, configured_id: &str) -> bool {
        matches!(configured_id, PACKED | BLUE | PATCH)
    }

    /// Run a selected feature at absolute X, Y, Z using the placement
    /// stream. Blue ice uses update flags 2 and icebergs use flags 3. Both
    /// require immediately visible writes and no deferred callbacks.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and invalid coordinates. Earlier writes remain
    /// visible if any subsequent live read or write fails.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        configured_id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if at
            .iter()
            .any(|v| !(i32::MIN + 16..=i32::MAX - 16).contains(v))
        {
            return Err(Error::Origin(at));
        }
        let state = match configured_id {
            PACKED => self.packed,
            BLUE => self.blue,
            PATCH => return self.patch(world, at, random),
            _ => return Err(Error::Feature(configured_id.to_owned())),
        };
        berg::Berg::draw(self, at, state, random)?.place(world, random)?;
        Ok(true)
    }

    fn read(&self, world: &impl OreWorld, at: Pos) -> Result<Material, Error> {
        if !(-64..320).contains(&at[1]) {
            return Ok(Material::Air);
        }
        let id = world.block(at).ok_or(Error::Read(at))?;
        self.materials
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(at))
    }

    fn patch(
        &self,
        world: &mut impl OreWorld,
        at @ [x, y, z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if y >= SEA_LEVEL
            || (self.read(world, at)? != Material::Water
                && self.read(world, [x, y - 1, z])? != Material::Water)
        {
            return Ok(false);
        }
        // The initial packed ice check excludes the block directly below.
        if !self.adjacent(world, at, Material::Packed, true)? {
            return Ok(false);
        }
        world.set_block(at, self.blue)?;
        for _ in 0..200 {
            let dy = random.next_int_bound(5)? - random.next_int_bound(6)?;
            let reach = if dy < 2 { 3 + dy / 2 } else { 3 };
            let mut offset = || -> Result<i32, InvalidBound> {
                Ok(random.next_int_bound(reach)? - random.next_int_bound(reach)?)
            };
            let candidate = [x + offset()?, y + dy, z + offset()?];
            if (-64..320).contains(&candidate[1])
                && matches!(
                    self.read(world, candidate)?,
                    Material::Air | Material::Water | Material::Packed | Material::Ice
                )
                && self.adjacent(world, candidate, Material::Blue, false)?
            {
                world.set_block(candidate, self.blue)?;
            }
        }
        Ok(true)
    }

    fn adjacent(
        &self,
        world: &impl OreWorld,
        [x, y, z]: Pos,
        target: Material,
        skip_down: bool,
    ) -> Result<bool, Error> {
        let positions = [
            [x, y - 1, z],
            [x, y + 1, z],
            [x, y, z - 1],
            [x, y, z + 1],
            [x - 1, y, z],
            [x + 1, y, z],
        ];
        for &at in &positions[usize::from(skip_down)..] {
            if self.read(world, at)? == target {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
