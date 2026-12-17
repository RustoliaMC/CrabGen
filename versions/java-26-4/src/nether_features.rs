//! Ordered Java 26.4 Nether decoration over overlapping carved chunks.
//!
//! Prepare the exterior terrain ring too. Decorate the interior centers in
//! row order, with X increasing fastest. Only release a chunk after the last
//! center that could write it. A failed pass can leave partial writes.

mod basalt;
mod catalog;
mod fungus;
mod place;
#[cfg(test)]
mod tests;
mod window;

use crate::{
    decoration::{self, Entry, Kind, Modifiers},
    deposits::Fluid,
    heightmaps,
    neighborhood::{BlockTick, FluidTick, Slot},
    nether::{Chunk, Terrain, VOLUME},
    ores::{self, Ores},
    postprocess,
};
use crabgen_data::{
    DataPack,
    blocks::{self, StateId},
};
use crabgen_nbt::Compound;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;
pub use window::{DecorationChunk, Window};

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

/// Invalid inputs or a feature that could not finish.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing registry resource.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Invalid state properties.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// Missing tag or malformed height data.
    #[error(transparent)]
    Heights(#[from] heightmaps::Error),
    /// Feature order or modifier error.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// Rejected world read, write or ore configuration.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// Unsupported random draw.
    #[error(transparent)]
    Bound(#[from] InvalidBound),
    /// Unknown state, tag or parameter.
    #[error("invalid Nether feature field {0}")]
    Field(&'static str),
    /// An unrecognized configured terminal was selected.
    #[error("unsupported Nether feature {0}")]
    Unsupported(String),
    /// The chunk is incomplete, outside the profile or in the wrong position.
    #[error("invalid Nether decoration chunk {0:?}")]
    Chunk([i32; 2]),
    /// The center row requires complete adjoining rows and a one-chunk border.
    #[error("invalid Nether decoration grid, {count} chunks with width {width}")]
    Grid {
        /// Total number of chunks.
        count: usize,
        /// Width including the terrain border.
        width: usize,
    },
}

/// Seeded rules and pre-resolved states for the Nether feature pass.
#[derive(Debug)]
pub struct Features<'a> {
    source: &'a Terrain,
    modifiers: Modifiers,
    heights: heightmaps::Rules,
    post: postprocess::Rules,
    ores: Ores,
    catalog: catalog::Catalog,
    void: StateId,
}

impl<'a> Features<'a> {
    /// Compile the stock Nether placement catalog for a prepared terrain source.
    ///
    /// # Errors
    ///
    /// Rejects missing or incompatible data and malformed placement chains.
    pub fn new(data: &DataPack, source: &'a Terrain) -> Result<Self, Error> {
        let blocks = source.blocks();
        Ok(Self {
            source,
            modifiers: Modifiers::nether(data, blocks)?,
            heights: heightmaps::Rules::load(data, blocks)?,
            post: postprocess::Rules::load(blocks)?,
            ores: Ores::load(data, blocks)?,
            catalog: catalog::Catalog::load(data, blocks)?,
            void: blocks
                .default_state("void_air")
                .ok_or(Error::Field("void_air"))?,
        })
    }

    /// Run biome decoration for every interior center of an X-fast grid.
    /// Width includes both outer columns.
    ///
    /// # Errors
    ///
    /// Rejects invalid neighborhoods and propagates feature errors.
    pub fn decorate_rows(
        &self,
        chunks: &mut [DecorationChunk],
        width: usize,
    ) -> Result<Vec<Vec<Slot>>, Error> {
        self.run(chunks, width, None)
    }

    /// Decorate the middle row of three equal X-fast rows.
    ///
    /// # Errors
    ///
    /// Rejects malformed rows or a failed placement.
    pub fn decorate_row(&self, chunks: &mut [DecorationChunk]) -> Result<Vec<Vec<Slot>>, Error> {
        self.decorate_rows(chunks, row_width(chunks.len())?)
    }

    /// Visit each structure before the biome features of its step. The
    /// callback receives a seeded stream, the center chunk, and the original
    /// schedule entry. Return `None` to omit a structure from the trace.
    ///
    /// # Errors
    ///
    /// Stops at the first invalid chunk, structure or feature.
    pub fn decorate_rows_with<E: From<Error>>(
        &self,
        chunks: &mut [DecorationChunk],
        width: usize,
        mut structures: impl FnMut(
            &mut Window<'_>,
            [i32; 2],
            Entry<'_>,
            &mut Random,
        ) -> Result<Option<bool>, E>,
    ) -> Result<Vec<Vec<Slot>>, E> {
        self.run(chunks, width, Some(&mut structures))
    }

    /// Decorate the middle row of three with the same callback and ordering
    /// as [`Self::decorate_rows_with`].
    ///
    /// # Errors
    ///
    /// Rejects malformed rows or a failed placement.
    pub fn decorate_row_with<E: From<Error>>(
        &self,
        chunks: &mut [DecorationChunk],
        structures: impl FnMut(
            &mut Window<'_>,
            [i32; 2],
            Entry<'_>,
            &mut Random,
        ) -> Result<Option<bool>, E>,
    ) -> Result<Vec<Vec<Slot>>, E> {
        self.decorate_rows_with(chunks, row_width(chunks.len())?, structures)
    }

    /// Decorate one center from an X-fast 3×3 window, without structures.
    /// Submit a center only once. Retain neighboring writes across calls.
    ///
    /// # Errors
    /// Rejects mismatched chunks or a failed placement.
    pub fn decorate_center(
        &self,
        neighborhood: [&mut DecorationChunk; 9],
    ) -> Result<Vec<Slot>, Error> {
        self.center(neighborhood, &mut None)
    }

    /// Decorate one center with the structure hook from [`Self::decorate_rows_with`].
    /// Supply a 3×3 X-fast window. The caller determines center order and
    /// retains shared chunks until their last possible neighboring writer.
    ///
    /// # Errors
    /// Rejects mismatched chunks or a failed placement.
    pub fn decorate_center_with<E: From<Error>>(
        &self,
        neighborhood: [&mut DecorationChunk; 9],
        mut structures: impl FnMut(
            &mut Window<'_>,
            [i32; 2],
            Entry<'_>,
            &mut Random,
        ) -> Result<Option<bool>, E>,
    ) -> Result<Vec<Slot>, E> {
        self.center(neighborhood, &mut Some(&mut structures))
    }

    fn center<E: From<Error>>(
        &self,
        neighborhood: [&mut DecorationChunk; 9],
        structures: &mut Option<&mut Callback<'_, E>>,
    ) -> Result<Vec<Slot>, E> {
        let mut window = Window::new(self, neighborhood)?;
        let center = window.center();
        let names = window.chunks.iter().flat_map(|c| c.names.iter().copied());
        let plan = self
            .modifiers
            .schedule()
            .plan(self.source.seed(), center, names, structures.is_some())
            .map_err(Error::from)?;
        let mut random = WorldgenRandom::new(Xoroshiro::new(0));
        let mut slots = Vec::new();
        for entry in plan.entries() {
            let before = random.count();
            let success = match entry.kind {
                Kind::Structure => {
                    let Some(visit) = structures.as_deref_mut() else {
                        continue;
                    };
                    random.set_seed(entry.seed);
                    let Some(success) = visit(&mut window, center, entry, &mut random)? else {
                        continue;
                    };
                    success
                }
                Kind::Feature => self.modifiers.visit(
                    entry,
                    center,
                    &mut random,
                    &mut window,
                    |world, id, at, random| self.place(world, id, at, random),
                )?,
            };
            slots.push(Slot {
                kind: entry.kind,
                step: entry.step,
                index: entry.index,
                success,
                draws: random.count().wrapping_sub(before),
            });
        }
        Ok(slots)
    }

    fn run<E: From<Error>>(
        &self,
        chunks: &mut [DecorationChunk],
        width: usize,
        mut structures: Option<&mut Callback<'_, E>>,
    ) -> Result<Vec<Vec<Slot>>, E> {
        let count = chunks.len();
        if width < 3 || count / width < 3 || !count.is_multiple_of(width) {
            return Err(Error::Grid { count, width }.into());
        }
        let mut output = Vec::new();
        for z in 0..count / width - 2 {
            for x in 0..width - 2 {
                let offsets = std::array::from_fn(|i| (z + i / 3) * width + x + i % 3);
                let neighborhood = chunks
                    .get_disjoint_mut(offsets)
                    .map_err(|_| Error::Grid { count, width })?;
                output.push(self.center(neighborhood, &mut structures)?);
            }
        }
        Ok(output)
    }
}

type Callback<'a, E> =
    dyn FnMut(&mut Window<'_>, [i32; 2], Entry<'_>, &mut Random) -> Result<Option<bool>, E> + 'a;

fn row_width(count: usize) -> Result<usize, Error> {
    let width = count / 3;
    if !count.is_multiple_of(3) || width < 3 {
        return Err(Error::Grid { count, width });
    }
    Ok(width)
}
