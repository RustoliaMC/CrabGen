//! Inspection and metadata for stopped saves from Java 26.4.

pub mod complete;
pub mod creatures;
pub mod entities;
pub mod fresh;
pub mod inspect;
pub mod journal;
mod metadata;
pub mod proto;
mod record;
pub mod session;
pub mod terrain;

pub use metadata::{GENERATION, LEVEL, Metadata, inspect};
pub(crate) use metadata::{check_dimension, read as read_metadata};
pub use record::RecordError;
pub(crate) use record::decode as decode_record;

use crate::{
    ChunkPlan,
    profile::{Dimension, ProfileError, WorldSettings},
};
use crabgen_anvil::{ChunkPos, Entry, Region, RegionPos};
use crabgen_nbt::Document;
use std::{
    io,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

/// Overworld root relative to the world directory.
pub const OVERWORLD: &str = Dimension::Overworld.directory();

/// Physical stores associated with a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// Block, biome and generation data.
    Terrain,
    /// Separate saved entities, where present.
    Entities,
    /// Points of interest, where present.
    Poi,
}

impl Store {
    /// Store directory below the dimension root.
    #[must_use]
    pub const fn directory(self) -> &'static str {
        match self {
            Self::Terrain => "region",
            Self::Entities => "entities",
            Self::Poi => "poi",
        }
    }
}

/// Verification failures. Reading stops at the first invalid input.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SaveError {
    /// Filesystem or metadata I/O error.
    #[error("{}: {source}", path.display())]
    Io {
        /// Affected file.
        path: PathBuf,
        /// Original failure.
        source: io::Error,
    },
    /// Invalid compressed metadata.
    #[error("{}: {source}", path.display())]
    Metadata {
        /// Metadata file.
        path: PathBuf,
        /// Failed NBT operation.
        source: crabgen_nbt::Error,
    },
    /// Incompatible or missing metadata field.
    #[error("Missing or unsupported world field {0}")]
    Field(&'static str),
    /// Incompatible game version.
    #[error(transparent)]
    Version(#[from] ProfileError),
    /// Wrong seed, preset or structure setting.
    #[error("World settings differ: expected {expected}, found {found}")]
    Settings {
        /// Settings supplied by the caller.
        expected: WorldSettings,
        /// Settings decoded from the save.
        found: WorldSettings,
    },
    /// Region file or record could not be read.
    #[error(transparent)]
    Region(#[from] crabgen_anvil::Error),
    /// Invalid record contents.
    #[error("{} chunk ({}, {}): {source}", path.display(), pos.x, pos.z)]
    Record {
        /// Region containing the record.
        path: PathBuf,
        /// Expected chunk position.
        pos: ChunkPos,
        /// Failed record check.
        source: RecordError,
    },
}

/// Counts of independently readable records in the selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Coverage {
    /// Full terrain chunks.
    pub terrain: u64,
    /// Entity records, including empty lists.
    pub entities: u64,
    /// Point-of-interest records, including empty sections.
    pub poi: u64,
}

/// Validated NBT and region header data for a selected record.
#[derive(Debug)]
pub struct Record {
    /// Type of record and associated directory.
    pub store: Store,
    /// Original slot metadata.
    pub entry: Entry,
    /// Full decoded NBT, including fields not checked by this reader.
    pub document: Document,
}

/// Validate a square of full Overworld chunks. Reads only the requested
/// records and the headers of the regions containing them.
///
/// # Errors
///
/// Rejects a wrong profile, missing terrain, malformed records or read errors.
/// See [`visit_records`] for the exact scope.
pub fn verify(
    root: &Path,
    settings: WorldSettings,
    chunks: &ChunkPlan,
) -> Result<Coverage, SaveError> {
    visit_records(root, settings, chunks, |_| Ok::<(), SaveError>(()))
}

/// Visit a square of full Overworld chunks in region and store order.
///
/// Reads the stopped save one record at a time. Every selected terrain slot
/// must exist. Entity and POI slots are optional. Each present record passes
/// structural checks. Block and biome palettes are decoded, but registry
/// membership and terrain generation accuracy are outside this check.
///
/// # Errors
///
/// Stops on a metadata mismatch, invalid region, missing or incomplete terrain,
/// malformed record, or visitor error. Earlier visits are not rolled back.
pub fn visit_records<E: From<SaveError>>(
    root: &Path,
    settings: WorldSettings,
    chunks: &ChunkPlan,
    visitor: impl FnMut(Record) -> Result<(), E>,
) -> Result<Coverage, E> {
    visit_dimension(root, settings, Dimension::Overworld, chunks, visitor)
}

/// Visit full records using the selected dimension's native coordinates.
/// Checks the generator metadata, store path and vertical section range.
///
/// # Errors
///
/// As for [`visit_records`]. Nether and End selections must also have
/// corresponding built-in dimension definitions.
pub fn visit_dimension<E: From<SaveError>>(
    root: &Path,
    settings: WorldSettings,
    dimension: Dimension,
    chunks: &ChunkPlan,
    mut visitor: impl FnMut(Record) -> Result<(), E>,
) -> Result<Coverage, E> {
    let metadata = inspect(root)?;
    metadata::check_dimension(&metadata, dimension)?;
    let found = metadata.settings;
    if settings != found {
        return Err(SaveError::Settings {
            expected: settings,
            found,
        }
        .into());
    }
    let folder = root.join(dimension.directory());
    let mut coverage = Coverage::default();
    for (region, xs, zs) in regions(chunks) {
        for store in [Store::Terrain, Store::Entities, Store::Poi] {
            let path = folder.join(store.directory()).join(region.file_name());
            let Some(mut file) = open(&path, store)? else {
                continue;
            };
            for z in zs.clone() {
                for x in xs.clone() {
                    let pos = ChunkPos::new(x, z);
                    if let Some(record) = read_record(&path, &mut file, pos, store, dimension)? {
                        visitor(record)?;
                        match store {
                            Store::Terrain => coverage.terrain += 1,
                            Store::Entities => coverage.entities += 1,
                            Store::Poi => coverage.poi += 1,
                        }
                    }
                }
            }
        }
    }
    Ok(coverage)
}

fn open(path: &Path, store: Store) -> Result<Option<Region>, SaveError> {
    if store != Store::Terrain {
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(SaveError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
            Ok(_) => (),
        }
    }
    Ok(Some(Region::open(path)?))
}

fn read_record(
    path: &Path,
    file: &mut Region,
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
) -> Result<Option<Record>, SaveError> {
    let error = |source| SaveError::Record {
        path: path.to_owned(),
        pos,
        source,
    };
    let Some(entry) = file.entry(pos)? else {
        if store == Store::Terrain {
            return Err(error(RecordError::Missing));
        }
        return Ok(None);
    };
    let bytes = file
        .read(pos, crabgen_anvil::Limits::default())?
        .ok_or_else(|| error(RecordError::Missing))?;
    let document = record::decode(&bytes, pos, store, dimension).map_err(error)?;
    Ok(Some(Record {
        store,
        entry,
        document,
    }))
}

fn spans(axis: RangeInclusive<i32>) -> impl Iterator<Item = RangeInclusive<i32>> {
    let (start, end) = axis.into_inner();
    (start.div_euclid(32)..=end.div_euclid(32))
        .map(move |r| start.max(r * 32)..=end.min(r * 32 + 31))
}

fn regions(
    plan: &ChunkPlan,
) -> impl Iterator<Item = (RegionPos, RangeInclusive<i32>, RangeInclusive<i32>)> {
    spans(plan.z()).flat_map(move |zs| {
        spans(plan.x()).map(move |xs| {
            let region = ChunkPos::new(*xs.start(), *zs.start()).region();
            (region, xs, zs.clone())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_clipped_negative_regions_once() {
        let plan = ChunkPlan::square(512, 0, 0).unwrap();
        let coverage: Vec<_> = regions(&plan).collect();
        assert_eq!(coverage.len(), 4);
        assert_eq!(coverage[0].0.file_name(), "r.-1.-1.mca");
        assert_eq!(coverage[0].1, -16..=-1);
        assert_eq!(coverage[3].2, 0..=15);
        assert_eq!(
            coverage
                .iter()
                .map(|(_, x, z)| x.clone().count() * z.clone().count())
                .sum::<usize>(),
            1024
        );
    }
}
