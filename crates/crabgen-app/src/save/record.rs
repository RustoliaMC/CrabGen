//! Structural validation for 26.4 dimension records.

use super::Store;
use crate::{
    palette::{self, Kind, Palette},
    profile::{Dimension, JAVA_26_4, ProfileError},
};
use crabgen_anvil::ChunkPos;
use crabgen_nbt::{Compound, Document, Limits, Tag};

/// The first failed structural check on a selected slot.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// An allocated terrain record was expected.
    #[error("Missing terrain record")]
    Missing,
    /// Decoding the record exceeded limits or failed.
    #[error(transparent)]
    Nbt(#[from] crabgen_nbt::Error),
    /// Incompatible data version.
    #[error(transparent)]
    Version(#[from] ProfileError),
    /// Invalid type or value.
    #[error("Invalid or missing field {0}")]
    Field(&'static str),
    /// Record belongs to another location.
    #[error("Stored coordinates differ from the slot")]
    Position,
    /// The stored generation status is earlier than full or unrecognized.
    #[error("Expected full chunk, found {0:?}")]
    Incomplete(String),
    /// A block-bearing vertical section is missing or repeated.
    #[error("Missing or duplicate section at Y={0}")]
    Section(i8),
    /// A palette container failed validation.
    #[error("Section Y={y} {kind:?}: {source}")]
    Palette {
        /// Vertical section coordinate.
        y: i8,
        /// Expected type.
        kind: Kind,
        /// Failed palette check.
        source: palette::Error,
    },
}

pub(crate) fn decode(
    bytes: &[u8],
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
) -> Result<Document, RecordError> {
    let doc = crabgen_nbt::decode(bytes, Limits::default())?;
    validate(&doc, pos, store, dimension)?;
    Ok(doc)
}

pub(super) fn validate(
    doc: &Document,
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
) -> Result<(), RecordError> {
    let root = &doc.root;
    let version = root
        .get("DataVersion")
        .and_then(Tag::as_int)
        .ok_or(RecordError::Field("DataVersion"))?;
    JAVA_26_4.check_data_version(version)?;
    match store {
        Store::Terrain => terrain(root, pos, dimension)?,
        Store::Entities => {
            if !matches!(root.get("Position"), Some(Tag::IntArray(coords)) if coords == &[pos.x,pos.z])
            {
                return Err(RecordError::Position);
            }
            root.get("Entities")
                .and_then(Tag::as_list)
                .ok_or(RecordError::Field("Entities"))?;
        }
        Store::Poi => {
            root.get("Sections")
                .and_then(Tag::as_compound)
                .ok_or(RecordError::Field("Sections"))?;
        }
    }
    Ok(())
}

fn terrain(root: &Compound, pos: ChunkPos, dimension: Dimension) -> Result<(), RecordError> {
    let range = JAVA_26_4.sections(dimension);
    for (key, expected) in [
        ("xPos", pos.x),
        ("zPos", pos.z),
        ("yPos", i32::from(range.start)),
    ] {
        if root.get(key).and_then(Tag::as_int) != Some(expected) {
            return Err(RecordError::Position);
        }
    }
    let status = root
        .get("status")
        .and_then(Tag::as_str)
        .ok_or(RecordError::Field("status"))?;
    if !JAVA_26_4.is_full(status) {
        return Err(RecordError::Incomplete(status.to_owned()));
    }
    let sections = root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or(RecordError::Field("sections"))?;
    let mut seen = [false; 256];
    for section in sections {
        let fields = section
            .as_compound()
            .ok_or(RecordError::Field("sections[]"))?;
        let y = fields
            .get("Y")
            .and_then(Tag::as_byte)
            .ok_or(RecordError::Field("Y"))?;
        if std::mem::replace(&mut seen[usize::from(y.cast_unsigned())], true) {
            return Err(RecordError::Section(y));
        }
        // Vanilla may store light one section above and below the block volume.
        if !range.contains(&y) {
            if (y == range.start - 1 || y == range.end)
                && !fields.contains_key("block_states")
                && !fields.contains_key("biomes")
            {
                continue;
            }
            return Err(RecordError::Field("Y"));
        }
        for (key, kind) in [
            ("block_states", Kind::BlockStates),
            ("biomes", Kind::Biomes),
        ] {
            let tag = fields.get(key).ok_or(RecordError::Field(key))?;
            Palette::decode(tag, kind).map_err(|source| RecordError::Palette {
                y,
                kind,
                source,
            })?;
        }
    }
    for y in range {
        if !seen[usize::from(y.cast_unsigned())] {
            return Err(RecordError::Section(y));
        }
    }
    Ok(())
}
