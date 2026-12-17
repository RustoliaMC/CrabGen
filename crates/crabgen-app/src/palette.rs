//! Java 26.4 block and biome section containers.
//!
//! Both containers store 4,096 cells in 26.4. Indices within each long run
//! from low bits to high bits, with padding above the last whole index.
//! Keep registry checks in the version provider, separate from the wire format.
//!
//! ```
//! use crabgen_app::palette::{CELLS, Kind, Palette, State};
//!
//! let air = State::new("minecraft:air");
//! let section = Palette::new(Kind::BlockStates, vec![air], vec![0; CELLS])?;
//! let packed = section.encode();
//! assert_eq!(Palette::decode(&packed, Kind::BlockStates)?, section);
//! # Ok::<(), crabgen_app::palette::Error>(())
//! ```

use crabgen_nbt::{Compound, Tag, TagType};
use std::{collections::BTreeMap, fmt};

#[cfg(test)]
mod tests;

/// Number of block or biome samples per section for Java 26.4.
pub const CELLS: usize = 16 * 16 * 16;

/// The two palette containers in a Java 26.4 section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Blocks, at least four bits per index for nonuniform sections.
    BlockStates,
    /// Biomes, at least one bit per index for nonuniform sections.
    Biomes,
}

impl Kind {
    fn bits(self, count: usize) -> u32 {
        let minimum = match self {
            Self::BlockStates => 4,
            Self::Biomes => 1,
        };
        (count - 1).bit_width().max(minimum)
    }
}

/// A logical block state or biome. Only blocks carry properties.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct State {
    /// Registry identifier, e.g. `minecraft:water`.
    pub id: String,
    /// Block state values keyed by property name.
    pub properties: BTreeMap<String, String>,
}

impl State {
    /// Create an entry with no properties. [`Palette::new`] checks it for the selected kind.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            properties: BTreeMap::new(),
        }
    }

    fn from_tag(tag: &Tag, kind: Kind) -> Option<Self> {
        if let Some(id) = tag.as_str() {
            return Some(Self::new(id));
        }
        if kind == Kind::Biomes {
            return None;
        }
        let fields = tag.as_compound()?;
        // NBT lists are homogeneous. 26.4 wraps bare string values under
        // the empty key when a list also contains property-bearing states.
        if let Some(wrapped) = fields.get("") {
            return (fields.len() == 1).then_some(Self::new(wrapped.as_str()?));
        }
        let mut state = Self::new(fields.get("id")?.as_str()?);
        if fields.len() != 1 {
            if fields.len() != 2 {
                return None;
            }
            for (key, value) in fields.get("properties")?.as_compound()? {
                state
                    .properties
                    .insert(key.clone(), value.as_str()?.to_owned());
            }
        }
        Some(state)
    }

    fn encode(&self, compound: bool) -> Tag {
        let id = Tag::String(self.id.clone());
        if !compound {
            return id;
        }
        if self.properties.is_empty() {
            return Tag::Compound(Compound::from([(String::new(), id)]));
        }
        let properties = self
            .properties
            .iter()
            .map(|(key, value)| (key.clone(), Tag::String(value.clone())))
            .collect();
        Tag::Compound(Compound::from([
            ("id".into(), id),
            ("properties".into(), Tag::Compound(properties)),
        ]))
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id)?;
        if !self.properties.is_empty() {
            f.write_str("[")?;
            for (i, (key, value)) in self.properties.iter().enumerate() {
                if i != 0 {
                    f.write_str(",")?;
                }
                write!(f, "{key}={value}")?;
            }
            f.write_str("]")?;
        }
        Ok(())
    }
}

/// Malformed palette metadata or invalid cell data.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Missing or unexpected field or wire type.
    #[error("invalid palette field {0}")]
    InvalidField(&'static str),
    /// Entry count was zero or exceeded [`CELLS`].
    #[error("expected 1 to {CELLS} palette entries, got {0}")]
    EntryCount(usize),
    /// Malformed entry at this palette position.
    #[error("invalid palette entry {0}")]
    InvalidEntry(usize),
    /// Number of unpacked indices differs from [`CELLS`].
    #[error("expected {CELLS} cells, got {0}")]
    CellCount(usize),
    /// Length of the packed data array disagrees with the palette width.
    #[error("expected {expected} packed longs, got {actual}")]
    WordCount {
        /// Required number of longs.
        expected: usize,
        /// Supplied number of longs.
        actual: usize,
    },
    /// A cell selected an out-of-range palette index.
    #[error("cell {cell} references invalid palette index {index}")]
    InvalidIndex {
        /// Zero-based cell position.
        cell: usize,
        /// Index stored for that cell.
        index: u16,
    },
}

/// A validated, ordered palette with one local index per cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    kind: Kind,
    entries: Vec<State>,
    indices: Vec<u16>,
}

impl Palette {
    /// Build a palette from 4,096 local indices in the section's storage order.
    ///
    /// # Errors
    ///
    /// Rejects malformed entries, biome properties, an empty or oversized palette,
    /// missing or extra cells and out-of-range indices.
    pub fn new(kind: Kind, entries: Vec<State>, indices: Vec<u16>) -> Result<Self, Error> {
        check_count(entries.len())?;
        if indices.len() != CELLS {
            return Err(Error::CellCount(indices.len()));
        }
        for (i, entry) in entries.iter().enumerate() {
            if entry.id.is_empty()
                || (kind == Kind::Biomes && !entry.properties.is_empty())
                || entry
                    .properties
                    .iter()
                    .any(|(k, v)| k.is_empty() || v.is_empty())
            {
                return Err(Error::InvalidEntry(i));
            }
        }
        if let Some((cell, &index)) = indices
            .iter()
            .enumerate()
            .find(|(_, index)| usize::from(**index) >= entries.len())
        {
            return Err(Error::InvalidIndex { cell, index });
        }
        Ok(Self {
            kind,
            entries,
            indices,
        })
    }

    /// Decode the contents of a `block_states` or `biomes` NBT compound.
    /// Padding in the high bits of each word is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] for malformed entries, invalid container shape,
    /// incorrect packed length or an index outside the palette.
    pub fn decode(container: &Tag, kind: Kind) -> Result<Self, Error> {
        let fields = container
            .as_compound()
            .ok_or(Error::InvalidField("container"))?;
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "palette" | "data"))
        {
            return Err(Error::InvalidField("container"));
        }
        let Some(Tag::List(entry_type, items)) = fields.get("palette") else {
            return Err(Error::InvalidField("palette"));
        };
        check_count(items.len())?;
        let entries = items
            .iter()
            .enumerate()
            .map(|(index, tag)| {
                if tag.tag_type() != *entry_type {
                    return Err(Error::InvalidEntry(index));
                }
                State::from_tag(tag, kind).ok_or(Error::InvalidEntry(index))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let indices = match (items.len(), fields.get("data")) {
            (1, None) => vec![0; CELLS],
            (2.., Some(Tag::LongArray(words))) => unpack(words, kind.bits(items.len()))?,
            _ => return Err(Error::InvalidField("data")),
        };
        Self::new(kind, entries, indices)
    }

    /// Encode the canonical homogeneous list and padded long array.
    /// Uniform sections omit the packed array. Padding bits are zeroed.
    #[must_use]
    pub fn encode(&self) -> Tag {
        let compound = self
            .entries
            .iter()
            .any(|entry| !entry.properties.is_empty());
        let element = if compound {
            TagType::Compound
        } else {
            TagType::String
        };
        let values = self
            .entries
            .iter()
            .map(|entry| entry.encode(compound))
            .collect();
        let mut fields = Compound::from([("palette".into(), Tag::List(element, values))]);
        if self.entries.len() > 1 {
            let words = pack(&self.indices, self.kind.bits(self.entries.len()));
            fields.insert("data".into(), Tag::LongArray(words));
        }
        Tag::Compound(fields)
    }

    /// Block state or biome container.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Ordered palette entries, one per local index.
    #[must_use]
    pub fn entries(&self) -> &[State] {
        &self.entries
    }

    /// All 4,096 local indices in storage order.
    #[must_use]
    pub fn indices(&self) -> &[u16] {
        &self.indices
    }

    /// Resolve a cell in storage order. Returns `None` for an out-of-range cell.
    #[must_use]
    pub fn state(&self, cell: usize) -> Option<&State> {
        self.indices
            .get(cell)
            .map(|&index| &self.entries[usize::from(index)])
    }

    /// Iterate all 4,096 cells in storage order without cloning the states.
    pub fn states(&self) -> impl ExactSizeIterator<Item = &State> {
        self.indices
            .iter()
            .map(|&index| &self.entries[usize::from(index)])
    }
}

fn check_count(count: usize) -> Result<(), Error> {
    if !(1..=CELLS).contains(&count) {
        return Err(Error::EntryCount(count));
    }
    Ok(())
}

fn unpack(words: &[i64], bits: u32) -> Result<Vec<u16>, Error> {
    let per_word = 64 / bits as usize;
    let expected = CELLS.div_ceil(per_word);
    if words.len() != expected {
        return Err(Error::WordCount {
            expected,
            actual: words.len(),
        });
    }
    let mask = (1u64 << bits) - 1;
    let mut indices = Vec::with_capacity(CELLS);
    for &word in words {
        let mut value = word.cast_unsigned();
        for _ in 0..per_word.min(CELLS - indices.len()) {
            indices.push(u16::try_from(value & mask).map_err(|_| Error::InvalidField("data"))?);
            value >>= bits;
        }
    }
    Ok(indices)
}

pub(crate) fn pack(indices: &[u16], bits: u32) -> Vec<i64> {
    let per_word = 64 / bits as usize;
    indices
        .chunks(per_word)
        .map(|group| {
            group
                .iter()
                .rev()
                .fold(0_u64, |word, &index| (word << bits) | u64::from(index))
                .cast_signed()
        })
        .collect()
}
