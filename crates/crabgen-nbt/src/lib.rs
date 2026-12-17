//! Bounded codec for named, big-endian Java Edition NBT compounds.
//!
//! Use [`decode`] after decompression of an Anvil record. Use [`decode_gzip`]
//! for a single gzip-compressed metadata file such as `level.dat`.
//!
//! ```
//! use crabgen_nbt::{Document, Limits, Tag, decode, encode};
//!
//! let mut doc = Document::default();
//! doc.root.insert("DataVersion".into(), Tag::Int(5136));
//! let bytes = encode(&doc, Limits::default())?;
//! let copy = decode(&bytes, Limits::default())?;
//! assert_eq!(copy.root.get("DataVersion").and_then(Tag::as_int), Some(5136));
//! # Ok::<(), crabgen_nbt::Error>(())
//! ```

mod decode;
mod encode;
mod error;
mod gzip;
mod text;

pub use decode::decode;
pub use encode::encode;
pub use error::{Error, ErrorKind};
pub use gzip::{decode_gzip, encode_gzip};

/// A named root compound, typically with an empty root name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    /// Root name as stored on disk.
    pub name: String,
    /// Fields keyed by their unique names.
    pub root: Compound,
}

/// Field ordering has no meaning in NBT. Encoding uses sorted keys.
pub type Compound = std::collections::BTreeMap<String, Tag>;

/// A single NBT value with its exact wire type.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    /// Signed 8-bit integer.
    Byte(i8),
    /// Signed 16-bit integer.
    Short(i16),
    /// Signed 32-bit integer.
    Int(i32),
    /// Signed 64-bit integer.
    Long(i64),
    /// IEEE 754 binary32.
    Float(f32),
    /// IEEE 754 binary64.
    Double(f64),
    /// Raw bytes, preserving each Java byte's bit pattern.
    ByteArray(Vec<u8>),
    /// Unicode text encoded as Java modified UTF-8 on disk.
    String(String),
    /// Ordered homogeneous elements. Empty lists retain the original element ID.
    List(TagType, Vec<Tag>),
    /// A group of named fields.
    Compound(Compound),
    /// Signed 32-bit integers.
    IntArray(Vec<i32>),
    /// Signed 64-bit integers.
    LongArray(Vec<i64>),
}

impl Tag {
    /// The type ID encoded before a named tag.
    #[must_use]
    pub const fn tag_type(&self) -> TagType {
        match self {
            Self::Byte(_) => TagType::Byte,
            Self::Short(_) => TagType::Short,
            Self::Int(_) => TagType::Int,
            Self::Long(_) => TagType::Long,
            Self::Float(_) => TagType::Float,
            Self::Double(_) => TagType::Double,
            Self::ByteArray(_) => TagType::ByteArray,
            Self::String(_) => TagType::String,
            Self::List(..) => TagType::List,
            Self::Compound(_) => TagType::Compound,
            Self::IntArray(_) => TagType::IntArray,
            Self::LongArray(_) => TagType::LongArray,
        }
    }

    /// Returns the exact byte value, without numeric coercion.
    #[must_use]
    pub const fn as_byte(&self) -> Option<i8> {
        if let Self::Byte(value) = self {
            Some(*value)
        } else {
            None
        }
    }

    /// Returns the exact int value, without numeric coercion.
    #[must_use]
    pub const fn as_int(&self) -> Option<i32> {
        if let Self::Int(value) = self {
            Some(*value)
        } else {
            None
        }
    }

    /// Returns the exact long value, without numeric coercion.
    #[must_use]
    pub const fn as_long(&self) -> Option<i64> {
        if let Self::Long(value) = self {
            Some(*value)
        } else {
            None
        }
    }

    /// Borrows the string value, if present.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// Borrows the elements of a list, if present.
    #[must_use]
    pub fn as_list(&self) -> Option<&[Tag]> {
        if let Self::List(_, value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// Borrows the compound, if present.
    #[must_use]
    pub const fn as_compound(&self) -> Option<&Compound> {
        if let Self::Compound(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

/// Numeric identifiers on disk. End is valid only as a compound terminator
/// or as the element type of an empty list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TagType {
    /// Terminator.
    End = 0,
    /// Signed 8-bit integer.
    Byte = 1,
    /// Signed 16-bit integer.
    Short = 2,
    /// Signed 32-bit integer.
    Int = 3,
    /// Signed 64-bit integer.
    Long = 4,
    /// IEEE 754 binary32.
    Float = 5,
    /// IEEE 754 binary64.
    Double = 6,
    /// Contiguous bytes.
    ByteArray = 7,
    /// Modified UTF-8.
    String = 8,
    /// Homogeneous list.
    List = 9,
    /// Named fields.
    Compound = 10,
    /// Array of signed 32-bit integers.
    IntArray = 11,
    /// Array of signed 64-bit integers.
    LongArray = 12,
}

impl TryFrom<u8> for TagType {
    type Error = ErrorKind;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::End),
            1 => Ok(Self::Byte),
            2 => Ok(Self::Short),
            3 => Ok(Self::Int),
            4 => Ok(Self::Long),
            5 => Ok(Self::Float),
            6 => Ok(Self::Double),
            7 => Ok(Self::ByteArray),
            8 => Ok(Self::String),
            9 => Ok(Self::List),
            10 => Ok(Self::Compound),
            11 => Ok(Self::IntArray),
            12 => Ok(Self::LongArray),
            _ => Err(ErrorKind::UnknownType(value)),
        }
    }
}

/// Per-document bounds. Check these before loading data from files as well.
/// The byte limits govern serialized lengths. In-memory trees have additional
/// overhead per tag, controlled by `max_tags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum uncompressed bytes, including root header. Default 16 MiB.
    pub max_bytes: usize,
    /// Maximum compressed bytes for gzip functions. Default 16 MiB.
    pub max_compressed_bytes: usize,
    /// Maximum tag count, including root and list items. Primitive arrays
    /// count as one tag each. Default 131,072.
    pub max_tags: usize,
    /// Maximum containers on a root-to-leaf path, including the root.
    /// A hard ceiling of 128 protects recursive calls. Default 64.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            max_compressed_bytes: 16 * 1024 * 1024,
            max_tags: 131_072,
            max_depth: 64,
        }
    }
}

impl Limits {
    fn check_depth(self, depth: usize, offset: usize) -> Result<(), Error> {
        if depth > self.max_depth.min(128) {
            Err(Error::new(offset, ErrorKind::DepthLimit))
        } else {
            Ok(())
        }
    }

    fn count_tags(&mut self, count: usize, offset: usize) -> Result<(), Error> {
        self.max_tags = self
            .max_tags
            .checked_sub(count)
            .ok_or_else(|| Error::new(offset, ErrorKind::TagLimit))?;
        Ok(())
    }
}
