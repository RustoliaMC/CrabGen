//! Java 26.4 full terrain records for a fresh vanilla dimension.
//!
//! This is a serialization boundary. The caller must finish generation,
//! postprocessing appropriate to the save point, and lighting before use.
//! It neither promotes protochunks nor writes to a world.

use super::terrain;
use crate::{
    palette::State,
    profile::{Dimension, JAVA_26_4},
};
use crabgen_java_26_4::{
    heightmaps::{self, Kind},
    light,
};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType};
use std::collections::BTreeSet;

mod structures;
#[cfg(test)]
mod tests;

/// A retained block or fluid tick in serialization order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick<'a> {
    /// Namespaced block or fluid type, independent of the current block.
    pub id: &'a str,
    /// Absolute block X, Y, Z. A pending tick may target outside build height.
    pub at: [i32; 3],
    /// Time relative to the save clock, including overdue ticks.
    pub delay: i32,
    /// Vanilla priority from −3 to 3 inclusive, zero for normal.
    pub priority: i32,
}

/// How the full chunk holds this block entity at save time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// A live block entity saved with full metadata.
    Loaded,
    /// An NBT payload still awaiting unpacking.
    Pending,
}

/// A block entity in the order supplied by the full chunk.
#[derive(Debug, PartialEq)]
pub struct BlockEntity {
    /// Full payload with `id`, `x`, `y` and `z`, excluding `keepPacked`.
    pub fields: Compound,
    /// Determines the saved `keepPacked` byte.
    pub packing: Packing,
}

/// All finalized terrain-store inputs for one 26.4 chunk.
/// Entity and POI stores are independent. No fields default to a completed stage.
#[derive(Debug)]
pub struct Input<'a, B, M, L = &'a [light::Section; light::SECTIONS]> {
    /// Final blocks, biomes, four heights and any remaining ordered marks.
    pub terrain: terrain::Input<'a, B, M, terrain::Update>,
    /// Finished center light sections, including both light-only boundaries.
    pub light: L,
    /// Complete `starts` and `References` compounds for the target chunk.
    pub structures: Compound,
    /// Scheduled block ticks in save order.
    pub block_ticks: &'a [Tick<'a>],
    /// Scheduled fluid ticks in save order.
    pub fluid_ticks: &'a [Tick<'a>],
    /// Saved block entities in save order.
    pub block_entities: Vec<BlockEntity>,
    /// World game time when this chunk was saved.
    pub last_update: i64,
    /// Time spent inhabited in ticks.
    pub inhabited_time: i64,
}

/// A full chunk input failed structural checks.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid terrain data or failed registry lookup.
    #[error(transparent)]
    Terrain(#[from] terrain::Error),
    /// Expected a different field shape or value.
    #[error("invalid full chunk field {0}")]
    Field(&'static str),
    /// Too many scheduled records for the default NBT tag budget.
    #[error("scheduled records exceed the NBT tag budget")]
    Budget,
    /// Invalid, duplicate, or misdirected saved event or block entity.
    #[error("invalid {field} entry {index}: {reason}")]
    Entry {
        /// Name of the saved list.
        field: &'static str,
        /// Zero-based position in the input list.
        index: usize,
        /// Violated constraint.
        reason: &'static str,
    },
    /// Bad structure ownership, type or payload.
    #[error("invalid structures.{field} entry {id}")]
    Structure {
        /// Either starts or references.
        field: &'static str,
        /// Offending registry key.
        id: String,
    },
}

/// Pack all four live maps after applying the last block changes.
#[must_use]
pub fn packed_heightmaps(maps: &heightmaps::Heightmaps) -> terrain::Heightmaps {
    terrain::Heightmaps {
        world_surface: maps.get(Kind::WorldSurface).packed(),
        ocean_floor: maps.get(Kind::OceanFloor).packed(),
        motion_blocking: maps.get(Kind::MotionBlocking).packed(),
        motion_blocking_no_leaves: maps.get(Kind::MotionBlockingNoLeaves).packed(),
    }
}

/// Convert the remaining absolute X, Y, Z marks at save time. Retain
/// duplicates and submission order without folding them into terrain flags.
///
/// # Errors
///
/// Rejects positions outside this chunk and lists exceeding the tag budget.
pub fn updates(position: [i32; 2], marks: &[[i32; 3]]) -> Result<Vec<terrain::Update>, Error> {
    updates_for(Dimension::Overworld, position, marks)
}

/// Convert absolute marks using the selected dimension's build range.
///
/// # Errors
///
/// Fails for out-of-bounds marks or too many NBT entries.
pub fn updates_for(
    dimension: Dimension,
    position: [i32; 2],
    marks: &[[i32; 3]],
) -> Result<Vec<terrain::Update>, Error> {
    if marks.len() > Limits::default().max_tags {
        return Err(terrain::Error::UpdateCount(marks.len()).into());
    }
    marks
        .iter()
        .enumerate()
        .map(|(index, &[x, y, z])| {
            let outside = || Error::Entry {
                field: "PostProcessing",
                index,
                reason: "outside chunk",
            };
            if [x.div_euclid(16), z.div_euclid(16)] != position
                || !JAVA_26_4.build_range(dimension).contains(&y)
            {
                return Err(outside());
            }
            Ok(terrain::Update {
                x: u8::try_from(x.rem_euclid(16)).map_err(|_| outside())?,
                y: i16::try_from(y).map_err(|_| outside())?,
                z: u8::try_from(z.rem_euclid(16)).map_err(|_| outside())?,
            })
        })
        .collect()
}

/// Assemble an in-memory `minecraft:full` terrain-store document.
///
/// The caller supplies complete, consistent results for this save point.
/// This function preserves ordered ticks, marks and block entities, writes
/// the packing flag, attaches finished light and emits the final status.
/// It cannot establish generation completeness from the block data alone.
/// Use [`terrain::encode_ordered`] to inspect unfinished generation.
/// Pass the returned document through [`crabgen_nbt::encode`] for bounded
/// wire encoding and validation of arbitrary nested NBT payloads.
///
/// # Errors
///
/// Rejects invalid terrain, negative inhabited time, malformed structure
/// containers, invalid or duplicate ticks and block entities, and incorrect
/// chunk ownership. Registry membership of ticks, block entities and
/// structures and the meaning of provider-specific payloads are the
/// caller's responsibility.
pub fn encode<'a, B: Copy + Ord, M: Copy + Ord>(
    input: Input<'_, B, M>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Document, Error> {
    encode_dimension(Dimension::Overworld, input, block_lookup, biome_lookup)
}

/// Build a full terrain document for the selected dimension. Light includes
/// the two boundaries, giving 26 sections in the Overworld or 18 elsewhere.
///
/// # Errors
///
/// Fails as [`encode`], or on wrong light counts or Nether skylight.
pub fn encode_dimension<'a, B: Copy + Ord, M: Copy + Ord, L: AsRef<[light::Section]> + Copy>(
    dimension: Dimension,
    input: Input<'_, B, M, L>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Document, Error> {
    let light = input.light;
    let mut doc = body(dimension, input, block_lookup, biome_lookup)?;
    finish(dimension, &mut doc, light.as_ref())?;
    Ok(doc)
}

pub(crate) fn finish(
    dimension: Dimension,
    doc: &mut Document,
    light: &[light::Section],
) -> Result<(), Error> {
    attach_light(dimension, &mut doc.root, light)?;
    doc.root.insert("isLightOn".into(), Tag::Byte(1));
    doc.root
        .insert("status".into(), Tag::String("minecraft:full".into()));
    Ok(())
}

/// Shared terrain fields before full lighting or partial status is attached.
pub(crate) fn body<'a, B: Copy + Ord, M: Copy + Ord, L>(
    dimension: Dimension,
    input: Input<'_, B, M, L>,
    block_lookup: impl FnMut(B) -> Option<State>,
    biome_lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Document, Error> {
    if input.inhabited_time < 0 {
        return Err(Error::Field("InhabitedTime"));
    }
    // Each tick is a compound with six fields, each block entity at
    // least a compound with five fields. Bound list expansion up front.
    let minimum = input
        .block_ticks
        .len()
        .saturating_add(input.fluid_ticks.len())
        .saturating_mul(7)
        .saturating_add(input.block_entities.len().saturating_mul(6));
    if minimum > Limits::default().max_tags {
        return Err(Error::Budget);
    }
    let position = input.terrain.position;
    structures::validate(position, &input.structures)?;
    let blocks = ticks(position, "block_ticks", input.block_ticks)?;
    let fluids = ticks(position, "fluid_ticks", input.fluid_ticks)?;
    let entities = block_entities(dimension, position, input.block_entities)?;
    let mut root = terrain::ordered_for(dimension, input.terrain, block_lookup, biome_lookup)?;
    root.extend([
        ("structures".into(), Tag::Compound(input.structures)),
        ("block_ticks".into(), blocks),
        ("fluid_ticks".into(), fluids),
        ("block_entities".into(), entities),
        ("LastUpdate".into(), Tag::Long(input.last_update)),
        ("InhabitedTime".into(), Tag::Long(input.inhabited_time)),
    ]);
    Ok(Document {
        name: String::new(),
        root,
    })
}

/// Attach initialized spill or finished layers without changing the chunk status.
pub(crate) fn attach_light(
    dimension: Dimension,
    root: &mut Compound,
    light: &[light::Section],
) -> Result<(), Error> {
    let Some(Tag::List(TagType::Compound, sections)) = root.get_mut("sections") else {
        return Err(Error::Field("sections"));
    };
    let [below, middle @ .., above] = light else {
        return Err(Error::Field("light"));
    };
    let range = JAVA_26_4.sections(dimension);
    if dimension == Dimension::Nether && light.iter().any(|layer| layer.sky.is_some()) {
        return Err(Error::Field("SkyLight"));
    }
    if sections.len() != middle.len() || sections.len() != range.len() {
        return Err(Error::Field("sections"));
    }
    for (section, data) in sections.iter_mut().zip(middle) {
        let Tag::Compound(fields) = section else {
            return Err(Error::Field("sections"));
        };
        add_layers(fields, data);
    }
    let top = range.end;
    for (y, data) in [(range.start - 1, below), (top, above)] {
        if data.block.is_some() || data.sky.is_some() {
            let mut fields = Compound::from([("Y".into(), Tag::Byte(y))]);
            add_layers(&mut fields, data);
            let index = if y == top { sections.len() } else { 0 };
            sections.insert(index, Tag::Compound(fields));
        }
    }
    Ok(())
}

fn add_layers(fields: &mut Compound, data: &light::Section) {
    for (key, array) in [("BlockLight", &data.block), ("SkyLight", &data.sky)] {
        if let Some(layer) = array {
            fields.insert(key.into(), Tag::ByteArray(layer.to_vec()));
        }
    }
}

fn identifier(id: &str) -> bool {
    let Some((namespace, path)) = id.split_once(':') else {
        return false;
    };
    let valid =
        |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.');
    !namespace.is_empty()
        && !path.is_empty()
        && namespace.bytes().all(valid)
        && path.bytes().all(|b| valid(b) || b == b'/')
}

fn compound_list(entries: Vec<Tag>) -> Tag {
    let kind = if entries.is_empty() {
        TagType::End
    } else {
        TagType::Compound
    };
    Tag::List(kind, entries)
}

fn ticks(position: [i32; 2], field: &'static str, ticks: &[Tick<'_>]) -> Result<Tag, Error> {
    let mut seen = BTreeSet::new();
    let mut entries = Vec::with_capacity(ticks.len());
    for (index, tick) in ticks.iter().enumerate() {
        let invalid = |reason| Error::Entry {
            field,
            index,
            reason,
        };
        let [x, y, z] = tick.at;
        if [x.div_euclid(16), z.div_euclid(16)] != position {
            return Err(invalid("outside chunk"));
        }
        if !identifier(tick.id) || !(-3..=3).contains(&tick.priority) {
            return Err(invalid("invalid type or priority"));
        }
        if !seen.insert((tick.at, tick.id)) {
            return Err(invalid("repeated type and position"));
        }
        entries.push(Tag::Compound(Compound::from([
            ("i".into(), Tag::String(tick.id.into())),
            ("p".into(), Tag::Int(tick.priority)),
            ("t".into(), Tag::Int(tick.delay)),
            ("x".into(), Tag::Int(x)),
            ("y".into(), Tag::Int(y)),
            ("z".into(), Tag::Int(z)),
        ])));
    }
    Ok(compound_list(entries))
}

fn block_entities(
    dimension: Dimension,
    position: [i32; 2],
    entities: Vec<BlockEntity>,
) -> Result<Tag, Error> {
    let mut seen = BTreeSet::new();
    let mut entries = Vec::with_capacity(entities.len());
    for (
        index,
        BlockEntity {
            mut fields,
            packing,
        },
    ) in entities.into_iter().enumerate()
    {
        let invalid = |reason| Error::Entry {
            field: "block_entities",
            index,
            reason,
        };
        let [Some(x), Some(y), Some(z)] =
            ["x", "y", "z"].map(|k| fields.get(k).and_then(Tag::as_int))
        else {
            return Err(invalid("missing integer coordinates"));
        };
        if [x.div_euclid(16), z.div_euclid(16)] != position
            || !JAVA_26_4.build_range(dimension).contains(&y)
        {
            return Err(invalid("outside chunk"));
        }
        if !seen.insert([x, y, z]) {
            return Err(invalid("repeated position"));
        }
        let pending = packing == Packing::Pending;
        if !fields
            .get("id")
            .and_then(Tag::as_str)
            .is_some_and(|id| identifier(id) || (pending && id == "DUMMY"))
        {
            return Err(invalid("invalid id"));
        }
        if fields
            .insert("keepPacked".into(), Tag::Byte(i8::from(pending)))
            .is_some()
        {
            return Err(invalid("packing flag supplied twice"));
        }
        entries.push(Tag::Compound(fields));
    }
    Ok(compound_list(entries))
}
