//! Binary codec diagnostics.

use std::{fmt, io};

/// An NBT error and its byte position.
#[derive(Debug)]
pub struct Error {
    /// Byte offset into the raw NBT data. Gzip errors refer to the compressed stream.
    pub offset: usize,
    /// Reason parsing or encoding stopped.
    pub kind: ErrorKind,
}

impl Error {
    pub(crate) const fn new(offset: usize, kind: ErrorKind) -> Self {
        Self { offset, kind }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NBT at byte {}: {}", self.offset, self.kind)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.kind.source()
    }
}

/// The failure category.
#[derive(Debug)]
#[non_exhaustive]
pub enum ErrorKind {
    /// A named compound root is required.
    InvalidRoot,
    /// Tag ID outside the binary format.
    UnknownType(u8),
    /// A field is missing some or all of its payload.
    Truncated,
    /// Data follows the root compound or the gzip member.
    TrailingData,
    /// More than one field has the same name within a compound.
    DuplicateName,
    /// A name or string is malformed or contains unpaired surrogates.
    InvalidText,
    /// A string, array or list length cannot be represented on disk.
    InvalidLength,
    /// Lists cannot mix tag types or contain End.
    InvalidList,
    /// Would exceed the document byte budget.
    ByteLimit,
    /// Would exceed the gzip byte budget.
    CompressedLimit,
    /// Would exceed the cumulative tag budget.
    TagLimit,
    /// Would exceed the configured or hard nesting limit.
    DepthLimit,
    /// Invalid gzip header, data, checksum or stream failure.
    Gzip(io::Error),
}

impl std::error::Error for ErrorKind {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Gzip(source) => Some(source),
            _ => None,
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRoot => f.write_str("expected a root compound"),
            Self::UnknownType(id) => write!(f, "unknown tag type {id}"),
            Self::Truncated => f.write_str("unexpected end of input"),
            Self::TrailingData => f.write_str("trailing bytes"),
            Self::DuplicateName => f.write_str("duplicate compound field"),
            Self::InvalidText => f.write_str("invalid modified UTF-8"),
            Self::InvalidLength => f.write_str("length outside NBT range"),
            Self::InvalidList => f.write_str("invalid list element type"),
            Self::ByteLimit => f.write_str("uncompressed byte limit exceeded"),
            Self::CompressedLimit => f.write_str("gzip byte limit exceeded"),
            Self::TagLimit => f.write_str("tag count limit exceeded"),
            Self::DepthLimit => f.write_str("nesting depth limit exceeded"),
            Self::Gzip(error) => write!(f, "gzip stream failure: {error}"),
        }
    }
}
