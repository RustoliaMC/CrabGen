//! Normal End decoration on X-fast grids of fresh 26.4 terrain.
//!
//! Start with a one-chunk terrain halo around the centers to decorate.
//! Keep both overlapping rows alive during a sweep. Only complete a chunk
//! once all nine centers that can affect it have run. Discard the affected
//! windows after an error because earlier writes remain visible.

mod chorus;
mod place;
mod spike;
#[cfg(test)]
mod tests;
mod window;

use crate::{
    decoration::{self, Kind, Modifiers},
    end::{self, Terrain},
    end_city::{self, Cities},
    end_city_blocks::{self, CityBlocks, Facing},
    heightmaps,
    neighborhood::Slot,
    ores::{self, OreWorld},
    pieces::{self, Generated},
    postprocess,
};
use crabgen_data::{
    DataPack,
    blocks::{self, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
pub use window::DecorationChunk;
use window::Window;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Fresh entity requests in placement order, using absolute coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Entity {
    /// End spike crystal on a bedrock base.
    Crystal {
        /// Crystal block, one block above the base.
        at: Pos,
        /// First angle drawn from the placement slot, in degrees.
        yaw: f32,
    },
    /// End city sentry marker.
    Shulker(Pos),
    /// End ship treasure frame.
    Elytra {
        /// Item frame's block position.
        at: Pos,
        /// Rotated outward direction.
        facing: Facing,
    },
}

impl Entity {
    /// Position used for chunk ownership and stable UUID generation.
    #[must_use]
    pub const fn at(self) -> Pos {
        match self {
            Self::Shulker(at) | Self::Crystal { at, .. } | Self::Elytra { at, .. } => at,
        }
    }

    /// Registry key for the spawned entity.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Shulker(_) => "minecraft:shulker",
            Self::Crystal { .. } => "minecraft:end_crystal",
            Self::Elytra { .. } => "minecraft:item_frame",
        }
    }
}

/// Failure preparing or decorating the normal End profile.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Failed to read a cache resource.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Invalid palette or properties.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// Invalid height or unknown state.
    #[error(transparent)]
    Heights(#[from] heightmaps::Error),
    /// Invalid modifier chain or schedule.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// Invalid live world operation.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// Invalid random bound.
    #[error(transparent)]
    Bound(#[from] InvalidBound),
    /// Unable to generate the End city layout.
    #[error(transparent)]
    Layout(#[from] end_city::Error),
    /// Unable to resolve the start or its links.
    #[error(transparent)]
    References(#[from] pieces::Error),
    /// Unsupported template operation or entity.
    #[error(transparent)]
    City(#[from] end_city_blocks::Error),
    /// Unsupported stock configuration or required state.
    #[error("invalid End feature field {0}")]
    Field(&'static str),
    /// Missing or invalid terrain chunk.
    #[error("invalid End decoration chunk {0:?}")]
    Chunk([i32; 2]),
    /// Row dimensions include the terrain halo.
    #[error("invalid End decoration grid of {count} chunks, width {width}")]
    Grid {
        /// Total number of chunks.
        count: usize,
        /// Chunks across the X axis, including the border columns.
        width: usize,
    },
}

/// Immutable End feature, height, and optional city rules for one world.
#[derive(Debug)]
pub struct Features<'a> {
    source: &'a Terrain,
    modifiers: Modifiers,
    heights: heightmaps::Rules,
    post: postprocess::Rules,
    palette: place::Palette,
    spikes: [spike::Spike; 10],
    cities: Option<(Cities, CityBlocks)>,
}

impl<'a> Features<'a> {
    /// Prepare the five normal End biome features. Enable structures for
    /// a standard world with city starts, references and placed pieces.
    ///
    /// # Errors
    /// Rejects incomplete registries, settings or templates.
    pub fn new(data: &DataPack, source: &'a Terrain, structures: bool) -> Result<Self, Error> {
        let blocks = source.blocks();
        let cities = if structures {
            Some((Cities::new(data, source)?, CityBlocks::new(data, blocks)?))
        } else {
            None
        };
        Ok(Self {
            source,
            modifiers: Modifiers::end(data)?,
            heights: heightmaps::Rules::load(data, blocks)?,
            post: postprocess::Rules::load(blocks)?,
            palette: place::Palette::new(data, blocks)?,
            spikes: spike::layout(source.seed())?,
            cities,
        })
    }

    /// Decorate each interior center from west to east in a strip of
    /// three rows. Keep the final two rows for the next call.
    ///
    /// # Errors
    /// Rejects incomplete windows, repeated centers and failed placements.
    pub fn decorate_row(&self, chunks: &mut [DecorationChunk]) -> Result<Vec<Vec<Slot>>, Error> {
        let count = chunks.len();
        let width = count / 3;
        if !count.is_multiple_of(3) {
            return Err(Error::Grid { count, width });
        }
        self.decorate_rows(chunks, width)
    }

    /// Decorate one center from an X-fast 3×3 window. Provide all End
    /// cities owned within eight chunks of the center, or an empty slice
    /// with structures disabled. Starts further away are ignored.
    ///
    /// # Errors
    /// Rejects mismatched chunks, repeated centers and failed placements.
    pub fn decorate_center(
        &self,
        neighborhood: [&mut DecorationChunk; 9],
        starts: &[Generated],
    ) -> Result<Vec<Slot>, Error> {
        if self.cities.is_none() && !starts.is_empty() {
            return Err(Error::Field("cities with structures disabled"));
        }
        self.decorate(&mut Window::new(self, neighborhood)?, starts)
    }

    /// Visit every interior center of a rectangular X-fast grid in row
    /// order. Include both outer columns in the width. The trace contains
    /// the selected feature slots and the city slot if structures are on.
    ///
    /// # Errors
    /// Rejects incomplete windows, repeated centers and failed placements.
    pub fn decorate_rows(
        &self,
        chunks: &mut [DecorationChunk],
        width: usize,
    ) -> Result<Vec<Vec<Slot>>, Error> {
        let count = chunks.len();
        if width < 3 || count / width < 3 || !count.is_multiple_of(width) {
            return Err(Error::Grid { count, width });
        }
        let [base_x, base_z] = chunks[0].terrain.position.map(i64::from);
        for (i, chunk) in chunks.iter().enumerate() {
            let [x, z] = chunk.terrain.position.map(i64::from);
            if usize::try_from(x - base_x) != Ok(i % width)
                || usize::try_from(z - base_z) != Ok(i / width)
            {
                return Err(Error::Chunk(chunk.terrain.position));
            }
        }
        let mut traces = Vec::with_capacity((width - 2) * (count / width - 2));
        let mut worker = self.source.worker();
        for z in 0..count / width - 2 {
            let start = (z + 1) * width;
            let starts = self.row_starts(
                &mut worker,
                chunks[start + 1].terrain.position,
                chunks[start + width - 2].terrain.position,
            )?;
            for x in 0..width - 2 {
                let offsets = std::array::from_fn(|i| (z + i / 3) * width + x + i % 3);
                let neighborhood = chunks
                    .get_disjoint_mut(offsets)
                    .map_err(|_| Error::Grid { count, width })?;
                let mut world = Window::new(self, neighborhood)?;
                let cx = world.center()[0];
                let first = starts.partition_point(|s| s.chunk()[0] < cx - 8);
                let end = starts.partition_point(|s| s.chunk()[0] <= cx + 8);
                traces.push(self.decorate(&mut world, &starts[first..end])?);
            }
        }
        Ok(traces)
    }

    // Distinct 20-chunk grid cells intersecting the row's reference halo.
    // A city shared by nearby centers is laid out only once per row.
    fn row_starts(
        &self,
        worker: &mut end::Worker<'_>,
        [left, z]: [i32; 2],
        last: [i32; 2],
    ) -> Result<Vec<Generated>, Error> {
        let mut starts = Vec::new();
        let Some((cities, _)) = &self.cities else {
            return Ok(starts);
        };
        let right = last[0];
        for x_cell in (left - 8).div_euclid(20)..=(right + 8).div_euclid(20) {
            for z_cell in (z - 8).div_euclid(20)..=(z + 8).div_euclid(20) {
                let owner = cities.candidate([x_cell * 20, z_cell * 20])?;
                if (left - 8..=right + 8).contains(&owner[0])
                    && owner[1].abs_diff(z) <= 8
                    && owner.iter().all(|v| (-1_874_999..=1_874_998).contains(v))
                    && let Some(start) = cities.generate(worker, owner)?
                {
                    starts.push(start);
                }
            }
        }
        starts.sort_unstable_by_key(Generated::chunk);
        Ok(starts)
    }

    fn decorate(&self, world: &mut Window<'_>, starts: &[Generated]) -> Result<Vec<Slot>, Error> {
        let center = world.center();
        let names = world
            .chunks
            .iter()
            .flat_map(|chunk| chunk.names.iter().copied());
        let plan = self.modifiers.schedule().plan(
            self.source.seed(),
            center,
            names,
            self.cities.is_some(),
        )?;
        let mut random = Random::new(Xoroshiro::new(0));
        let mut slots = Vec::new();
        for entry in plan.entries() {
            let before = random.count();
            let success = match entry.kind {
                Kind::Structure if entry.id == end_city::ID => {
                    let Some((_, table)) = &self.cities else {
                        return Err(Error::Field("end_city"));
                    };
                    let linked = pieces::linked(center, starts, end_city::ID);
                    random.set_seed(entry.seed);
                    for start in &linked {
                        table.place_with(world, center, start, &mut random, Window::city)?;
                    }
                    !linked.is_empty()
                }
                Kind::Structure => continue,
                Kind::Feature => self.modifiers.visit(
                    entry,
                    center,
                    &mut random,
                    world,
                    |world, id, at, random| self.place(world, id, at, random),
                )?,
            };
            #[cfg(test)]
            world.chunks[4].trace.push((
                self.modifiers
                    .configured_id(entry.id)
                    .unwrap_or(entry.id)
                    .to_owned(),
                random.clone().next_long(),
            ));
            slots.push(Slot {
                kind: entry.kind,
                step: entry.step,
                index: entry.index,
                success,
                draws: random.count().wrapping_sub(before),
            });
        }
        world.chunks[4].structures = pieces::structures(center, starts)?;
        world.chunks[4].visited = true;
        Ok(slots)
    }
}
