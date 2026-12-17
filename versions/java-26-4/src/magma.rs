//! Underwater magma placement for normal Java Edition 26.4 terrain.

use crate::{
    light,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
const WATER: u8 = 1 << 6;
const AIR: u8 = 1 << 7;
const SIDES: [(Pos, u8); 5] = [
    ([0, -1, 0], 1 << 1),
    ([0, 0, -1], 1 << 3),
    ([1, 0, 0], 1 << 4),
    ([0, 0, 1], 1 << 2),
    ([-1, 0, 0], 1 << 5),
];

/// Failure to classify the floor or apply a magma feature.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Registry data could not be loaded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Required state or configuration was unavailable.
    #[error("invalid 26.4 underwater magma field {0}")]
    Field(&'static str),
    /// Light occlusion rules could not be prepared.
    #[error(transparent)]
    Geometry(#[from] light::Error),
    /// Origin leaves no room for the search.
    #[error("invalid underwater magma origin {0:?}")]
    Origin(Pos),
    /// A live block state could not be read.
    #[error("missing block at {0:?} during magma placement")]
    Read(Pos),
    /// A requested block replacement failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
}

/// Immutable face tests and replacement state.
#[derive(Debug)]
pub struct Magma {
    states: Box<[u8]>,
    target: StateId,
}

impl Magma {
    /// Compile the pinned underwater magma rules once per registry.
    ///
    /// # Errors
    ///
    /// Rejects unrecognized feature parameters, state IDs and material tags.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let raw = data.worldgen("feature", "minecraft:underwater_magma")?;
        if raw["type"] != "minecraft:underwater_magma"
            || raw["floor_search_range"] != 5
            || raw["placement_radius_around_floor"] != 1
            || raw["placement_probability_per_valid_position"] != 0.5
        {
            return Err(Error::Field("configuration"));
        }
        let light = light::Rules::load(data, blocks)?;
        let mut states = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("registry"))?;
            let kind = match state.name() {
                "minecraft:air" | "minecraft:void_air" | "minecraft:cave_air" => AIR,
                "minecraft:water" => WATER,
                _ => 0,
            };
            states.push(
                kind | light
                    .full_faces(id, state.name())
                    .ok_or(Error::Field("geometry"))?,
            );
        }
        Ok(Self {
            states: states.into_boxed_slice(),
            target: blocks
                .default_state("magma_block")
                .ok_or(Error::Field("magma_block"))?,
        })
    }

    /// Search the live water column and attempt placements around its floor.
    /// The caller applies flag-2 region writes, including postprocessing above.
    ///
    /// # Errors
    ///
    /// Rejects invalid coordinates, missing states and failed writes.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        at: Pos,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<bool, Error> {
        if at
            .into_iter()
            .any(|v| !(i32::MIN + 6..=i32::MAX - 6).contains(&v))
        {
            return Err(Error::Origin(at));
        }
        let Some(floor) = find_floor(at, |pos| Ok(self.read(world, pos)? & WATER != 0))? else {
            return Ok(false);
        };
        let [x, _, z] = at;
        let mut wrote = false;
        // BlockPos.betweenClosed varies X first. The chance filter runs
        // before any state tests and therefore consumes all 27 floats.
        for bz in z - 1..=z + 1 {
            for by in floor - 1..=floor + 1 {
                for bx in x - 1..=x + 1 {
                    let pos = [bx, by, bz];
                    if random.next_float() < 0.5 && self.enclosed(world, pos)? {
                        world.set_block(pos, self.target)?;
                        wrote = true;
                    }
                }
            }
        }
        Ok(wrote)
    }

    fn read(&self, world: &impl OreWorld, at: Pos) -> Result<u8, Error> {
        if !(-64..320).contains(&at[1]) {
            return Ok(AIR);
        }
        let state = world.block(at).ok_or(Error::Read(at))?;
        self.states
            .get(usize::from(state.get()))
            .copied()
            .ok_or(Error::Read(at))
    }

    fn enclosed(&self, world: &impl OreWorld, at: Pos) -> Result<bool, Error> {
        if self.read(world, at)? & (AIR | WATER) != 0 {
            return Ok(false);
        }
        for (offset, mask) in SIDES {
            let pos = std::array::from_fn(|i| at[i] + offset[i]);
            if self.read(world, pos)? & mask == 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

// The inclusive five-block scan starts in water and accepts the first
// non-water block. The independent upward scan cannot affect this feature.
fn find_floor(
    [x, y, z]: Pos,
    mut water: impl FnMut(Pos) -> Result<bool, Error>,
) -> Result<Option<i32>, Error> {
    if !water([x, y, z])? {
        return Ok(None);
    }
    for dy in 1..5 {
        if !water([x, y - dy, z])? {
            return Ok(Some(y - dy));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_search_counts_origin_and_requires_water() {
        let check = |depth: i32| find_floor([0, -24, 0], |[_, y, _]| Ok(y > -24 - depth)).unwrap();
        assert_eq!(check(0), None);
        assert_eq!(check(1), Some(-25));
        assert_eq!(check(4), Some(-28));
        assert_eq!(check(5), None);
    }

    #[test]
    #[ignore = "needs 26.4 profile and MagmaVectors output"]
    fn stock_faces() {
        let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let blocks = BlockRegistry::load(&data).unwrap();
        let rules = Magma::load(&data, &blocks).unwrap();
        let input = std::fs::read(std::env::var_os("CRABGEN_MAGMA").unwrap()).unwrap();
        assert_eq!(input.len(), rules.states.len() * 3);
        let mut errors = std::collections::BTreeMap::new();
        for (i, row) in input.as_chunks::<3>().0.iter().enumerate() {
            let id = u16::from_be_bytes([row[0], row[1]]);
            assert_eq!(i, usize::from(id));
            if rules.states[i] != row[2] {
                let state = blocks.state(StateId::new(id)).unwrap();
                *errors
                    .entry((state.name(), rules.states[i], row[2]))
                    .or_insert(0_usize) += 1;
            }
        }
        assert_eq!(errors, std::collections::BTreeMap::new());
    }
}
