//! Read-only discovery and bounded coverage scans of stopped 26.4 saves.
//!
//! [`scan`] streams diagnostics and counts missing terrain arithmetically.
//! For locations of gaps, page through [`missing`] separately. Neither
//! operation claims a lock or performs repairs. Keep the save stopped
//! throughout the scan and while paging.
//!
//! ```no_run
//! use crabgen_app::{action::Cancellation, profile::Dimension, save::inspect,
//!     selection::{Selection, Shape, Size}};
//! use std::path::Path;
//! let root = Path::new("world");
//! let stop = Cancellation::default();
//! let area = Selection::centered(Shape::Square, [0, 0], Size::Side(512))?;
//! let report = inspect::scan(root, Dimension::Overworld, Some(&area), &stop,
//!     |issue| eprintln!("{}: {}", issue.path.display(), issue.problem))?;
//! if report.missing.is_some_and(|n| n > 0) {
//!     for gap in inspect::missing(root, Dimension::Overworld, &area, &stop)?.take(10) {
//!         let gap = gap?;
//!         println!("{}: {} missing", gap.path.display(), gap.mask.chunk_count());
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod scan;
pub use scan::scan;
pub(crate) use scan::with_progress;

use super::{Store, session};
use crate::{
    action::Cancellation,
    profile::{Dimension, GameVersion, JAVA_26_4, WorldSettings},
    selection::Selection,
    traversal::RegionMask,
};
use crabgen_anvil::{ChunkPos, Region};
use std::{
    io,
    path::{Path, PathBuf},
};

/// A scan cannot safely continue. Local record failures are streamed
/// individually as [`Issue`] values instead.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Unsupported profile, layout, or file type.
    #[error(transparent)]
    World(#[from] session::Error),
    /// A directory could not be enumerated.
    #[error("Cannot enumerate {}: {source}",path.display())]
    Directory {
        /// Affected store.
        path: PathBuf,
        /// Filesystem failure.
        source: io::Error,
    },
    /// A region header or external reference could not be read.
    #[error(transparent)]
    Region(#[from] crabgen_anvil::Error),
    /// Enumeration was cancelled.
    #[error("Inspection cancelled")]
    Cancelled,
    /// Selected terrain counts no longer agree with the input.
    #[error("World changed while inspecting {}. Stop all writers and retry",.0.display())]
    Changed(PathBuf),
}

/// One physical dimension's layout under the selected world root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Built-in dimension declared by generation settings.
    pub dimension: Dimension,
    /// Expected location, including for a dimension with no saved chunks.
    pub path: PathBuf,
    /// Physical store directories that exist. An empty directory is included.
    pub stores: Vec<Store>,
}

/// Metadata-only view. Coverage requires a separate [`scan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    /// Matched game release.
    pub version: GameVersion,
    /// Inherited settings.
    pub settings: WorldSettings,
    /// Native Overworld, Nether and End layout in that order.
    pub dimensions: [Layout; 3],
}

/// Read the supported writer profile and report which store directories exist.
/// This does not acquire a session, visit region files or create directories.
///
/// # Errors
/// Rejects unsupported definitions, ambiguous layouts and unreadable metadata.
pub fn discover(root: &Path) -> Result<World, Error> {
    let metadata = session::inspect(root)?;
    let mut dimensions =
        [Dimension::Overworld, Dimension::Nether, Dimension::End].map(|dimension| Layout {
            dimension,
            path: root.join(dimension.directory()),
            stores: Vec::new(),
        });
    for layout in &mut dimensions {
        for store in [Store::Terrain, Store::Entities, Store::Poi] {
            if session::present(&layout.path.join(store.directory()), true)? {
                layout.stores.push(store);
            }
        }
    }
    Ok(World {
        version: JAVA_26_4,
        settings: metadata.settings,
        dimensions,
    })
}

/// Count of selected records, or of all allocated records when no area is given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    /// Number of selected chunks, absent for an unbounded inventory.
    pub requested: Option<u64>,
    /// Missing terrain slots. Absent when no selection defines expected coverage.
    pub missing: Option<u64>,
    /// Structurally readable full terrain.
    pub full: u64,
    /// Recognized earlier generation stages.
    pub partial: u64,
    /// Unclassified terrain slots, including every selected slot under an unreadable header.
    pub unresolved: u64,
    /// Structurally readable entity records, including any orphans.
    pub entities: u64,
    /// Structurally readable POI records, including any orphans.
    pub poi: u64,
    /// Number of relevant region files encountered across all stores.
    pub regions: u64,
    /// Diagnostics for damaged, malformed or unreadable inputs across all stores.
    pub corrupt: u64,
    /// Diagnostics for unrecognized versions, stages or incompatible inputs.
    pub unsupported: u64,
    /// Ancillary records without terrain and sidecars without an external record.
    pub orphaned: u64,
}

/// A nonfatal finding. More than one finding can concern a single chunk.
#[derive(Debug)]
pub struct Issue {
    /// Affected store.
    pub store: Store,
    /// Affected file, including an external payload where known.
    pub path: PathBuf,
    /// Absolute chunk position when the header or file name provides it.
    pub pos: Option<ChunkPos>,
    /// Detailed diagnostic.
    pub problem: Problem,
}

/// Reason for a local diagnostic.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Problem {
    /// Known incomplete terrain stage.
    #[error("Incomplete terrain at stage {0}")]
    Partial(String),
    /// File or payload cannot be decoded.
    #[error("Unreadable record: {0}")]
    Corrupt(#[source] Error),
    /// Incompatible data or a noncanonical name.
    #[error("Unsupported input: {0}")]
    Unsupported(#[source] Error),
    /// Ancillary data with no corresponding terrain allocation.
    #[error("Record has no corresponding terrain slot")]
    Orphan,
    /// External data with no corresponding external allocation.
    #[error("Sidecar has no corresponding external record")]
    StaleSidecar,
}

/// One nonempty group of absent terrain slots in a single region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// Expected terrain region path.
    pub path: PathBuf,
    /// Exact missing positions in ascending Anvil slot order.
    pub mask: RegionMask,
    /// Why the slots are missing.
    pub reason: Absence,
}

/// Physical source of a terrain gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absence {
    /// No region file exists.
    NoFile,
    /// Region exists but its allocation table has vacant slots.
    EmptySlots,
}

/// Stream gaps in region traversal order, one compact mask per affected file.
/// Callers can bound output with `take`. Only headers are read. Corrupt or
/// incompatible payloads in occupied slots remain allocated and do not count
/// as gaps. A header error is returned for that region and iteration continues.
///
/// # Errors
/// Rejects unreadable metadata or an unsupported layout before traversal.
/// Individual items may fail on unreadable headers, unsafe paths or cancellation.
pub fn missing<'a>(
    root: &Path,
    dimension: Dimension,
    area: &Selection,
    stop: &'a Cancellation,
) -> Result<impl Iterator<Item = Result<Gap, Error>> + use<'a>, Error> {
    check(stop)?;
    session::inspect(root)?;
    let folder = root
        .join(dimension.directory())
        .join(Store::Terrain.directory());
    let mut targets = area.regions();
    let mut done = false;
    Ok(std::iter::from_fn(move || {
        if done {
            return None;
        }
        for mask in targets.by_ref() {
            if stop.cancelled() {
                done = true;
                return Some(Err(Error::Cancelled));
            }
            let path = folder.join(mask.position().file_name());
            match gap(path, mask) {
                Ok(None) => {}
                Ok(Some(data)) => return Some(Ok(data)),
                Err(error) => return Some(Err(error)),
            }
        }
        done = true;
        None
    }))
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn open(path: &Path) -> Result<Option<Region>, Error> {
    if !session::present(path, false)? {
        return Ok(None);
    }
    session::check_file(path, false)?;
    Ok(Some(Region::open(path)?))
}

fn gap(path: PathBuf, mask: RegionMask) -> Result<Option<Gap>, Error> {
    let Some(region) = open(&path)? else {
        return Ok(Some(Gap {
            path,
            mask,
            reason: Absence::NoFile,
        }));
    };
    let mut rows = *mask.rows();
    for entry in region.entries() {
        let slot = entry.pos.slot();
        rows[slot / 32] &= !(1 << (slot % 32));
    }
    Ok(
        RegionMask::from_rows(mask.position(), rows).map(|mask| Gap {
            path,
            mask,
            reason: Absence::EmptySlots,
        }),
    )
}
