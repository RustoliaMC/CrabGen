//! A verified snapshot of local vanilla Java Edition 26.4 generation inputs.
//!
//! Open a cache once before scheduling work. All lookups then read its
//! original, verified bytes even if the files on disk change.
//!
//! ```no_run
//! use crabgen_data::DataPack;
//!
//! let pack = DataPack::open("test/runs/data-dev/26.4")?;
//! let normal = pack.worldgen("world_preset", "minecraft:normal")?;
//! assert!(normal.get("dimensions").is_some());
//! # Ok::<(), crabgen_data::Error>(())
//! ```

pub mod blocks;
mod cache;

use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt, io,
    path::{Path, PathBuf},
};

/// Java Edition release for these inputs.
pub const VERSION: &str = "26.4";

/// Save format identifier for the release.
pub const DATA_VERSION: i32 = 5136;

/// A cache load, integrity check or lookup failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// An expected file or directory was inaccessible.
    #[error("{}: {source}", path.display())]
    Io {
        /// Affected filesystem path.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// Only the exact manifests produced by the pinned extractor are accepted.
    #[error("unrecognized or invalid Java {VERSION} generation manifest at {}", .0.display())]
    Manifest(PathBuf),
    /// A file or directory is a link, special file or unexpected entry.
    #[error("unexpected cache entry {}", .0.display())]
    Unexpected(PathBuf),
    /// A required file has been removed or modified.
    #[error("missing or modified cache member {0}")]
    Integrity(String),
    /// A cache member exceeded the size bound for this version.
    #[error("oversized cache member {}", .0.display())]
    TooLarge(PathBuf),
    /// A requested path or resource identifier is malformed or outside vanilla.
    #[error("invalid vanilla resource path or identifier {0:?}")]
    InvalidPath(String),
    /// The selected cache profile does not contain this resource.
    #[error("resource absent from generation cache: {0}")]
    Missing(String),
    /// A JSON document could not be parsed.
    #[error("invalid JSON in {path}: {source}")]
    Json {
        /// Affected document.
        path: String,
        /// Original parser error.
        source: serde_json::Error,
    },
}

/// Immutable data from a single validated Java 26.4 cache.
///
/// Share this with workers through references or an `Arc`. Parsing the
/// resources into generation-specific data structures belongs to the version
/// provider.
pub struct DataPack {
    fingerprint: String,
    reports: bool,
    files: BTreeMap<String, Box<[u8]>>,
}

impl fmt::Debug for DataPack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataPack")
            .field("fingerprint", &self.fingerprint)
            .field("reports", &self.reports)
            .field("file_count", &self.files.len())
            .finish()
    }
}

impl DataPack {
    /// Verify a local cache produced by `test/vanilla/prepare_data.py`,
    /// with or without optional Java reports. Loads all members into memory.
    ///
    /// # Errors
    ///
    /// Rejects unknown manifests, missing or modified files, links, unexpected
    /// entries, oversized data or filesystem failures.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        cache::load(path.as_ref(), &cache::PROFILES)
    }

    /// SHA-256 fingerprint of the sorted generation file index.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Whether this cache includes the optional registry and climate reports.
    #[must_use]
    pub const fn has_reports(&self) -> bool {
        self.reports
    }

    /// Cache-relative paths, in ascending order, excluding the manifest.
    pub fn paths(&self) -> impl ExactSizeIterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// Return a copy of a verified resource, for example a binary structure
    /// template. Use forward slashes in the relative path.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPath`] on an invalid path and
    /// [`Error::Missing`] when the resource is absent.
    pub fn bytes(&self, path: &str) -> Result<Vec<u8>, Error> {
        Ok(self.member(path)?.to_vec())
    }

    /// Parse one JSON document by its cache-relative path. The parser uses
    /// round-trip floating point conversion for generation coefficients.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed or absent paths or invalid JSON.
    pub fn json(&self, path: &str) -> Result<Value, Error> {
        let bytes = self.member(path)?;
        serde_json::from_slice(bytes).map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        })
    }

    /// Read a vanilla worldgen registry entry by resource ID.
    ///
    /// The registry is a single directory name, for example `density_function`.
    /// Both `minecraft:overworld/depth` and `overworld/depth` are accepted.
    ///
    /// # Errors
    ///
    /// Rejects invalid registries or resource IDs, non-Minecraft namespaces,
    /// missing entries and malformed JSON.
    pub fn worldgen(&self, registry: &str, id: &str) -> Result<Value, Error> {
        if !valid_segment(registry) {
            return Err(Error::InvalidPath(registry.to_owned()));
        }
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        if !valid_path(name) {
            return Err(Error::InvalidPath(id.to_owned()));
        }
        self.json(&format!("data/minecraft/worldgen/{registry}/{name}.json"))
    }

    fn member(&self, path: &str) -> Result<&[u8], Error> {
        if !valid_path(path) {
            return Err(Error::InvalidPath(path.to_owned()));
        }
        self.files
            .get(path)
            .map(AsRef::as_ref)
            .ok_or_else(|| Error::Missing(path.to_owned()))
    }
}

fn valid_segment(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'))
}

fn valid_path(path: &str) -> bool {
    path.split('/').all(valid_segment)
}
