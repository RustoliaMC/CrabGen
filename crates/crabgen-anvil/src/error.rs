//! Typed format, I/O and resource failures with region and chunk context.

use crate::ChunkPos;
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

/// Error with a region or sidecar path and the affected chunk, if known.
#[derive(Debug)]
pub struct Error {
    /// Input or output file where the failure occurred.
    pub path: PathBuf,
    /// Absolute chunk coordinates. Call [`ChunkPos::slot`] for the index.
    pub pos: Option<ChunkPos>,
    /// Detailed cause.
    pub kind: ErrorKind,
}

impl Error {
    pub(crate) fn new(path: &Path, pos: Option<ChunkPos>, kind: ErrorKind) -> Self {
        Self {
            path: path.to_owned(),
            pos,
            kind,
        }
    }

    pub(crate) fn io(path: &Path, pos: Option<ChunkPos>, error: io::Error) -> Self {
        Self::new(path, pos, ErrorKind::Io(error))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path.display())?;
        if let Some(pos) = self.pos {
            write!(f, " chunk ({}, {}) slot {}", pos.x, pos.z, pos.slot())?;
        }
        write!(f, ": {}", self.kind)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.kind)
    }
}

/// Cause of an Anvil operation failure.
#[derive(Debug)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Filesystem or stream failure.
    Io(io::Error),
    /// File name is noncanonical or region coordinates exceed chunk range.
    InvalidName,
    /// An input is a symlink or not a regular file.
    InvalidFile,
    /// Header missing or partial sector at end of file.
    InvalidSize,
    /// A location touches the header, has zero length or extends beyond EOF.
    InvalidLocation,
    /// Two slots claim at least one common sector.
    Overlap(ChunkPos),
    /// The record's declared length conflicts with its allocation or storage mode.
    InvalidLength,
    /// Unsupported compression code (without the sidecar flag).
    UnsupportedCompression(u8),
    /// The compressed stream is malformed or has trailing bytes.
    InvalidStream,
    /// Stored data exceeds the configured limit.
    StoredLimit,
    /// Uncompressed data exceeds the configured limit.
    DecodedLimit,
    /// A requested payload allocation could not be reserved.
    Allocation,
    /// Wrong region for the given absolute chunk.
    WrongRegion,
    /// The same chunk was submitted twice.
    Duplicate,
    /// An unreferenced sidecar exists for this chunk.
    StaleSidecar,
    /// A prior write failed. This writer cannot be finished.
    FailedWrite,
    /// An editor or recovery operation holds the same region lock.
    Busy,
    /// A previous edit left staged files or a transaction journal.
    RecoveryRequired,
    /// The private workspace or journal is invalid or ambiguous.
    InvalidJournal,
    /// A file no longer matches the expected identity or contents.
    Changed,
    /// A staged record failed its verification check.
    Verification,
    /// Publication is confirmed. Only transaction cleanup failed.
    Committed(Box<ErrorKind>),
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Io(error) => return error.fmt(f),
            Self::InvalidName => "expected a canonical r.<x>.<z>.mca file name",
            Self::InvalidFile => "expected a regular file without symlinks",
            Self::InvalidSize => "missing region header or partial sector",
            Self::InvalidLocation => "invalid sector allocation",
            Self::Overlap(other) => return write!(f, "sector overlap with slot {}", other.slot()),
            Self::InvalidLength => "invalid record length for this allocation",
            Self::UnsupportedCompression(code) => {
                return write!(f, "unsupported compression code {code}");
            }
            Self::InvalidStream => "malformed compressed stream",
            Self::StoredLimit => "stored payload exceeds limit",
            Self::DecodedLimit => "decoded payload exceeds limit",
            Self::Allocation => "unable to allocate payload memory",
            Self::WrongRegion => "chunk outside region",
            Self::Duplicate => "duplicate chunk in output",
            Self::StaleSidecar => "unreferenced external chunk file",
            Self::FailedWrite => "writer has already failed",
            Self::Busy => "another editor holds the region lock",
            Self::RecoveryRequired => "unfinished edit, recover the region first",
            Self::InvalidJournal => "invalid or ambiguous transaction workspace",
            Self::Changed => "region or sidecar changed unexpectedly",
            Self::Verification => "staged record verification failed",
            Self::Committed(error) => {
                return write!(f, "publication committed, cleanup failed: {error}");
            }
        })
    }
}

impl std::error::Error for ErrorKind {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(cause) => Some(cause),
            Self::Committed(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
