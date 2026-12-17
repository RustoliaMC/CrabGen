//! In-memory terrain fields for a Java 26.4 dimension.
//!
//! The result intentionally has no generation status. It is suitable for
//! inspecting intermediate terrain and cannot stand alone as a full chunk.

use crate::{
    palette::{self, CELLS, Kind, Palette, State},
    profile::{Dimension, JAVA_26_4},
};
use crabgen_nbt::{Compound, Tag, TagType};
use std::collections::{BTreeMap, btree_map::Entry};

#[cfg(test)]
mod tests;

const VOLUME: usize = 24 * CELLS;

/// Four packed heightmaps for the supplied block volume. Use the version
/// provider's computed arrays. A map has 256 nine-bit heights, seven per long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heightmaps {
    /// Highest non-air block, plus one, relative to the build floor.
    pub world_surface: [i64; 37],
    /// Highest block satisfying the motion tag, in the same units.
    pub ocean_floor: [i64; 37],
    /// Motion tag or nonempty fluid.
    pub motion_blocking: [i64; 37],
    /// No-leaves motion tag or nonempty fluid.
    pub motion_blocking_no_leaves: [i64; 37],
}

/// Borrowed input for one chunk. Each volume contains 98,304 cells in
/// the Overworld or 65,536 in the Nether and End. Use X fastest, then Z,
/// then ascending Y from the dimension's build floor.
/// Registry IDs are local to their source and never written to the save.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a, B, M, U = bool> {
    /// Absolute chunk coordinates in X, Z order.
    pub position: [i32; 2],
    /// One block state ID per cell.
    pub blocks: &'a [B],
    /// One biome ID per cell, at the same resolution as blocks.
    pub biomes: &'a [M],
    /// One flag per cell for [`encode`] or the event sequence for [`encode_ordered`].
    pub updates: &'a [U],
    /// Heights computed from the supplied block states.
    pub heightmaps: &'a Heightmaps,
}

/// One postprocessing request, in placement order. Repeated requests matter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    /// Chunk-local X in `0..16`.
    pub x: u8,
    /// Absolute block Y within the dimension.
    pub y: i16,
    /// Chunk-local Z in `0..16`.
    pub z: u8,
}

/// Why the input cannot be encoded as Java 26.4 terrain fields.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The provider cannot supply this chunk.
    #[error("chunk {0:?} lies beyond the 30 million block limit")]
    Position([i32; 2]),
    /// A volume has the wrong number of cells.
    #[error("expected {expected} {field} cells, got {actual}")]
    Volume {
        /// Required cell count for this dimension.
        expected: usize,
        /// Affected input.
        field: &'static str,
        /// Actual number of cells.
        actual: usize,
    },
    /// A height exceeds the selected build height or a word contains nonzero padding.
    #[error("invalid packed {key} word {word}")]
    Heightmap {
        /// Saved field name.
        key: &'static str,
        /// Zero-based long index.
        word: usize,
    },
    /// A request lies outside the supplied chunk.
    #[error("postprocessing request {index} is out of bounds: {update:?}")]
    Update {
        /// Zero-based index in the supplied event stream.
        index: usize,
        /// Invalid request.
        update: Update,
    },
    /// Requests alone exceed the default NBT tag budget.
    #[error("postprocessing request count {0} exceeds the NBT tag budget")]
    UpdateCount(usize),
    /// The registry lookup failed for one of the provided IDs.
    #[error("unknown {kind:?} ID in section Y={y} at cell {cell}")]
    Unknown {
        /// Block states or biomes.
        kind: Kind,
        /// Section Y.
        y: i8,
        /// First occurrence in the section, X fastest.
        cell: usize,
    },
    /// Invalid resolved state or palette layout.
    #[error("invalid {kind:?} palette in section Y={y}: {source}")]
    Palette {
        /// Block states or biomes.
        kind: Kind,
        /// Section Y.
        y: i8,
        /// Failed palette validation.
        source: palette::Error,
    },
}

/// Assemble the three coordinate fields, `DataVersion`, `sections`,
/// `Heightmaps` and `PostProcessing`. No files are opened or written.
///
/// Supply registry lookups for the exact provider that built the chunk.
/// Each distinct ID is resolved at most once per call. For block states
/// use canonical palette properties, omitting them for default states.
/// Palette order follows first occurrence within a section.
///
/// Boolean flags emit at most one request per cell in the terrain pass's
/// column order. Use [`encode_ordered`] for subsequent placement events
/// and for round trips of existing lists.
///
/// # Errors
///
/// Rejects invalid coordinates, wrong volume lengths, malformed packed
/// heights, unknown IDs and invalid palette entries. This checks the height
/// encoding. The caller must compute heights for the same block volume.
///
/// # Examples
///
/// ```
/// use crabgen_app::{palette::State, save::terrain::{encode, Heightmaps, Input}};
///
/// let maps = Heightmaps {
///     world_surface: [0; 37], ocean_floor: [0; 37],
///     motion_blocking: [0; 37], motion_blocking_no_leaves: [0; 37],
/// };
/// let ids = vec![0_u16; 98_304];
/// let updates = vec![false; ids.len()];
/// let fields = encode(
///     Input {
///         position: [-1, 0], blocks: &ids, biomes: &ids, updates: &updates,
///         heightmaps: &maps,
///     },
///     |_| Some(State::new("minecraft:air")),
///     |_| Some("minecraft:plains"),
/// )?;
/// assert!(!fields.contains_key("status"));
/// # Ok::<(), crabgen_app::save::terrain::Error>(())
/// ```
pub fn encode<'a, B: Copy + Ord, M: Copy + Ord>(
    input: Input<'_, B, M>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Compound, Error> {
    assemble(
        Dimension::Overworld,
        &input,
        block_lookup,
        biome_lookup,
        |flags| {
            if flags.len() != VOLUME {
                return Err(Error::Volume {
                    field: "update",
                    expected: VOLUME,
                    actual: flags.len(),
                });
            }
            Ok(flags.as_chunks::<CELLS>().0.iter().map(offsets).collect())
        },
    )
}

/// Assemble the same partial fields as [`encode`] from an ordered stream
/// of postprocessing requests. Preserve duplicates and order within each
/// section. The saved lists do not retain order across sections.
///
/// # Errors
///
/// As for [`encode`], with the update volume replaced by a list of
/// positions. Rejects out-of-bounds positions and request counts exceeding
/// [`crabgen_nbt::Limits::default`]'s tag budget.
pub fn encode_ordered<'a, B: Copy + Ord, M: Copy + Ord>(
    input: Input<'_, B, M, Update>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Compound, Error> {
    ordered_for(Dimension::Overworld, input, block_lookup, biome_lookup)
}

pub(super) fn ordered_for<'a, B: Copy + Ord, M: Copy + Ord>(
    dimension: Dimension,
    input: Input<'_, B, M, Update>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Compound, Error> {
    assemble(dimension, &input, block_lookup, biome_lookup, |marks| {
        ordered_offsets(dimension, marks)
    })
}

fn assemble<'a, B: Copy + Ord, M: Copy + Ord, U>(
    dimension: Dimension,
    input: &Input<'_, B, M, U>,
    block_lookup: impl FnMut(B) -> Option<State>,
    mut biome_lookup: impl FnMut(M) -> Option<&'a str>,
    postprocessing: impl FnOnce(&[U]) -> Result<Vec<Tag>, Error>,
) -> Result<Compound, Error> {
    if input
        .position
        .iter()
        .any(|c| !(-1_875_000..1_875_000).contains(c))
    {
        return Err(Error::Position(input.position));
    }
    let range = JAVA_26_4.sections(dimension);
    let expected = range.len() * CELLS;
    for (field, actual) in [("block", input.blocks.len()), ("biome", input.biomes.len())] {
        if actual != expected {
            return Err(Error::Volume {
                field,
                expected,
                actual,
            });
        }
    }
    let maps = heightmaps(dimension, input.heightmaps)?;
    let updates = postprocessing(input.updates)?;
    let mut blocks = cached(block_lookup);
    let mut biomes = cached(|id| biome_lookup(id).map(State::new));
    let mut sections = Vec::with_capacity(range.len());
    for (index, y) in range.clone().enumerate() {
        let cells = index * CELLS..(index + 1) * CELLS;
        let block_data = section(
            Kind::BlockStates,
            y,
            &input.blocks[cells.clone()],
            &mut blocks,
        )?;
        let biome_data = section(Kind::Biomes, y, &input.biomes[cells], &mut biomes)?;
        sections.push(Tag::Compound(Compound::from([
            ("Y".into(), Tag::Byte(y)),
            ("block_states".into(), block_data),
            ("biomes".into(), biome_data),
        ])));
    }
    let [x, z] = input.position;
    Ok(Compound::from([
        ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
        ("xPos".into(), Tag::Int(x)),
        ("yPos".into(), Tag::Int(i32::from(range.start))),
        ("zPos".into(), Tag::Int(z)),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
        ("Heightmaps".into(), maps),
        ("PostProcessing".into(), Tag::List(TagType::List, updates)),
    ]))
}

fn cached<I: Copy + Ord>(
    mut lookup: impl FnMut(I) -> Option<State>,
) -> impl FnMut(I) -> Option<State> {
    let mut states = BTreeMap::new();
    move |id| states.entry(id).or_insert_with(|| lookup(id)).clone()
}

fn section<I: Copy + Ord>(
    kind: Kind,
    y: i8,
    ids: &[I],
    resolve: &mut impl FnMut(I) -> Option<State>,
) -> Result<Tag, Error> {
    let error = |source| Error::Palette { kind, y, source };
    let mut local = BTreeMap::new();
    let mut entries = Vec::new();
    let mut indices = Vec::with_capacity(CELLS);
    // Most runs are stone or air. Resolve a run once and emit its indices
    // together. A local ID is assigned only on its first appearance.
    for run in ids.chunk_by(|a, b| a == b) {
        let id = run[0];
        let index = match local.entry(id) {
            Entry::Occupied(slot) => *slot.get(),
            Entry::Vacant(slot) => {
                let state = resolve(id).ok_or(Error::Unknown {
                    kind,
                    y,
                    cell: indices.len(),
                })?;
                let index = u16::try_from(entries.len())
                    .map_err(|_| error(palette::Error::EntryCount(entries.len())))?;
                entries.push(state);
                *slot.insert(index)
            }
        };
        indices.resize(indices.len() + run.len(), index);
    }
    Ok(Palette::new(kind, entries, indices)
        .map_err(error)?
        .encode())
}

fn offsets(flags: &[bool; CELLS]) -> Tag {
    if !flags.contains(&true) {
        return Tag::List(TagType::End, Vec::new());
    }
    let mut positions = Vec::new();
    // ChunkTerrainBuilder walks X, then Z, then descends each column. The
    // short's nibble order differs from the section palette's cell order.
    for x in 0..16_i16 {
        for z in 0..16_i16 {
            for y in (0..16_i16).rev() {
                let cell = x | (z << 4) | (y << 8);
                if flags[usize::from(cell.cast_unsigned())] {
                    positions.push(Tag::Short(x | (y << 4) | (z << 8)));
                }
            }
        }
    }
    Tag::List(TagType::Short, positions)
}

fn ordered_offsets(dimension: Dimension, updates: &[Update]) -> Result<Vec<Tag>, Error> {
    if updates.len() > crabgen_nbt::Limits::default().max_tags {
        return Err(Error::UpdateCount(updates.len()));
    }
    let range = JAVA_26_4.sections(dimension);
    let start = i16::from(range.start) * 16;
    let end = i16::from(range.end) * 16;
    let mut sections = vec![Vec::new(); range.len()];
    for (index, &update) in updates.iter().enumerate() {
        let Update { x, y, z } = update;
        if x >= 16 || z >= 16 || !(start..end).contains(&y) {
            return Err(Error::Update { index, update });
        }
        let section = usize::from((y - start).cast_unsigned() / 16);
        let packed = i16::from(x) | ((y & 15) << 4) | (i16::from(z) << 8);
        sections[section].push(Tag::Short(packed));
    }
    Ok(sections
        .into_iter()
        .map(|entries| {
            let ty = if entries.is_empty() {
                TagType::End
            } else {
                TagType::Short
            };
            Tag::List(ty, entries)
        })
        .collect())
}

fn heightmaps(dimension: Dimension, maps: &Heightmaps) -> Result<Tag, Error> {
    let range = JAVA_26_4.build_range(dimension);
    let limit = u64::from(range.end.abs_diff(range.start));
    let mut fields = Compound::new();
    for (key, words) in [
        ("WORLD_SURFACE", &maps.world_surface),
        ("OCEAN_FLOOR", &maps.ocean_floor),
        ("MOTION_BLOCKING", &maps.motion_blocking),
        ("MOTION_BLOCKING_NO_LEAVES", &maps.motion_blocking_no_leaves),
    ] {
        for (word, &packed) in words.iter().enumerate() {
            let mut bits = packed.cast_unsigned();
            let count = (256 - word * 7).min(7);
            for _ in 0..count {
                if bits & 511 > limit {
                    return Err(Error::Heightmap { key, word });
                }
                bits >>= 9;
            }
            if bits != 0 {
                return Err(Error::Heightmap { key, word });
            }
        }
        fields.insert(key.into(), Tag::LongArray(words.to_vec()));
    }
    Ok(Tag::Compound(fields))
}
