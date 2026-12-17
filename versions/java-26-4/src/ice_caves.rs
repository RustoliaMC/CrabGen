//! 26.4 crevasses and speleothems using live terrain and the counted placement stream.

mod column;
mod config;
mod crevasse;
mod large;
mod spikes;
#[cfg(test)]
mod tests;

use crate::{
    decoration, heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

const LARGE: &str = "minecraft:large_icicle";
const LARGE_DRIPSTONE: &str = "minecraft:large_dripstone";
const DRIP_CLUSTER: &str = "minecraft:dripstone_cluster";
const SULFUR_CLUSTER: &str = "minecraft:sulfur_spike_cluster";

const DRIP_UP: &str = "minecraft:pointed_dripstone#/features/0/feature";
const DRIP_DOWN: &str = "minecraft:pointed_dripstone#/features/1/feature";
const SULFUR_UP: &str = "minecraft:sulfur_spike#/features/0/feature";
const SULFUR_DOWN: &str = "minecraft:sulfur_spike#/features/1/feature";
const CLUSTER: &str = "minecraft:icicle_cluster";
const CREVASSE: &str = "minecraft:ice_crevasse";

/// Failure to load or apply an ice cave feature.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required local input is unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Unknown state or invalid properties.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// Missing block tag or predicate.
    #[error(transparent)]
    Predicate(#[from] heightmaps::Error),
    /// Invalid or unsupported input field.
    #[error("unsupported ice cave setting {0}")]
    Field(&'static str),
    /// Unsupported configured feature ID.
    #[error("unknown ice cave feature {0}")]
    Feature(String),
    /// The placement origin has no room for offsets.
    #[error("invalid ice cave origin {0:?}")]
    Origin(Pos),
    /// Missing or unknown live block.
    #[error("missing or invalid ice cave state at {0:?}")]
    Read(Pos),
    /// The generation heightmap is unavailable.
    #[error("missing world generation surface at {0:?}")]
    Height([i32; 2]),
    /// Failure in the outer placement chain.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A nested selector or placement failed.
    #[error(transparent)]
    Branch(#[from] crate::branches::Error),
    /// A random bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A live block write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
}

const BARRIER: u8 = 1;
const CARVABLE: u8 = 2;
const STONE: u8 = 4;
const LARGE_BASE: u8 = 8;
const DRIP_BASE: u8 = 16;
const SULFUR_BASE: u8 = 32;
const POINTED: u8 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Material {
    Air,
    Water,
    Lava,
    Other,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    id: StateId,
    material: Material,
    wet: bool,
    mask: u8,
}

impl Cell {
    fn has(self, tag: u8) -> bool {
        self.mask & tag != 0
    }
    fn open(self) -> bool {
        matches!(self.material, Material::Air | Material::Water)
    }
    fn void_or_liquid(self) -> bool {
        self.material != Material::Other
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java float providers and Gaussian draws narrow to single precision"
)]
fn narrow(n: f64) -> f32 {
    n as f32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Local cave dimensions and squared distances fit in a float"
)]
fn local(n: i32) -> f32 {
    n as f32
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java converts bounded cave dimensions and block coordinates to int"
)]
fn whole(n: f64) -> i32 {
    n as i32
}

/// Immutable states and providers for packed ice formations, hanging
/// icicles, ice crevasses, dripstone and sulfur spikes.
#[derive(Debug)]
pub struct IceCaves {
    large: config::Large,
    large_dripstone: config::Large,
    dripstone: spikes::Spikes,
    sulfur: spikes::Spikes,
    cluster: config::Cluster,
    crevasse: config::Crevasse,
    cells: Box<[Cell]>,
    points: [[StateId; 4]; 2],
    air: StateId,
    void_air: StateId,
    packed: StateId,
    water: StateId,
    brittle: StateId,
}

impl IceCaves {
    /// Whether this configured terminal ID is supported. Pointed dripstone
    /// and sulfur spike selectors reach their inline IDs via [`crate::branches::Branches`].
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        matches!(
            id,
            LARGE
                | CLUSTER
                | CREVASSE
                | LARGE_DRIPSTONE
                | DRIP_CLUSTER
                | SULFUR_CLUSTER
                | DRIP_UP
                | DRIP_DOWN
                | SULFUR_UP
                | SULFUR_DOWN
        )
    }

    /// Run one feature at absolute X, Y, Z with immediately visible writes.
    /// Large icicles require the generation surface for neighboring columns.
    /// Retain the same counted stream across features of the current chunk
    /// to preserve cached Gaussian draws.
    ///
    /// # Errors
    ///
    /// Rejects unsupported feature IDs and invalid coordinates. A failed
    /// read or write aborts the attempt with earlier writes still visible.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if at
            .iter()
            .any(|v| !(i32::MIN + 1024..=i32::MAX - 1024).contains(v))
        {
            return Err(Error::Origin(at));
        }
        match id {
            LARGE => self.large(world, at, &self.large, random),
            LARGE_DRIPSTONE => self.large(world, at, &self.large_dripstone, random),
            DRIP_CLUSTER => self.dripstone.cluster(self, world, at, random),
            SULFUR_CLUSTER => self.sulfur.cluster(self, world, at, random),
            DRIP_UP | DRIP_DOWN => self.dripstone.single(self, world, at, random),
            SULFUR_UP | SULFUR_DOWN => self.sulfur.single(self, world, at, random),
            CLUSTER => self.cluster(world, at, random),
            CREVASSE => self.crevasse(world, at, random),
            _ => Err(Error::Feature(id.to_owned())),
        }
    }

    fn read(&self, world: &impl OreWorld, at: Pos) -> Result<Cell, Error> {
        let id = if (-64..320).contains(&at[1]) {
            world.block(at).ok_or(Error::Read(at))?
        } else {
            self.void_air
        };
        self.cells
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(at))
    }

    fn write(world: &mut impl OreWorld, at: Pos, state: StateId) -> Result<(), Error> {
        if (-64..320).contains(&at[1]) {
            world.set_block(at, state)?;
        }
        Ok(())
    }
}
