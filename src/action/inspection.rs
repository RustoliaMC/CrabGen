//! Bounded reports for the interactive inspector and CLI.
//!
//! The inventory default covers every built-in dimension. Scans resolve
//! one explicit selection in the target dimension's own coordinates.
mod details;
use super::{
    Cancellation, Error, Progress,
    selection::{self, Adjustment, Anchor},
};
use crate::{
    profile::Dimension,
    save::inspect,
    selection::{self as geometry, Selection, Shape, Size},
};
use std::{
    fmt,
    path::{Path, PathBuf},
};

/// Number of samples for each diagnostic group unless specified.
pub const DEFAULT_LIMIT: u8 = 8;
/// Maximum number of samples per diagnostic group and dimension.
pub const MAX_LIMIT: u8 = 64;

/// Read-only record inspection target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// All allocated records, optionally restricted to one dimension.
    Inventory(Option<Dimension>),
    /// One complete Anvil region, in region coordinates.
    Region {
        /// Native dimension.
        dimension: Dimension,
        /// Signed X and Z from the file name.
        position: [i32; 2],
    },
    /// Selected chunks within one dimension, with optional saved anchors.
    Scan {
        /// Native dimension.
        dimension: Dimension,
        /// Selection geometry or saved anchor.
        anchor: Anchor,
        /// Per-edge size adjustment.
        adjustment: Adjustment,
    },
}

/// Validate the complete 512-block square for a region name.
///
/// # Errors
/// Rejects overflow and regions crossing the supported world limit.
pub fn region([x, z]: [i32; 2]) -> Result<Selection, geometry::Error> {
    let center = |v: i32| {
        v.checked_mul(512)
            .and_then(|n| n.checked_add(256))
            .ok_or(geometry::Error::OutOfBounds)
    };
    Selection::centered(Shape::Square, [center(x)?, center(z)?], Size::Side(512))
}

impl Scope {
    /// Explicit dimension, absent for an inventory across all dimensions.
    #[must_use]
    pub const fn dimension(self) -> Option<Dimension> {
        match self {
            Self::Inventory(dimension) => dimension,
            Self::Region { dimension, .. } | Self::Scan { dimension, .. } => Some(dimension),
        }
    }

    fn area(self, root: &Path) -> Result<Option<Selection>, Error> {
        match self {
            Self::Inventory(_) => Ok(None),
            Self::Region { position, .. } => Ok(Some(region(position)?)),
            Self::Scan {
                dimension,
                anchor,
                adjustment,
            } => {
                let area = match anchor {
                    Anchor::Area(area) => area,
                    _ => selection::resolve(root, dimension, anchor)?.0,
                };
                Ok(Some(adjustment.apply(area)?))
            }
        }
    }
}

/// One request shared by command line and desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Stopped native Java 26.4 save.
    pub world: PathBuf,
    /// Dimensions and selection to inspect.
    pub scope: Scope,
    /// Samples per dimension and group. Zero requests totals only.
    /// Values above [`MAX_LIMIT`] are clamped.
    pub limit: u8,
}

/// One dimension of a completed report.
#[derive(Debug, Clone)]
pub struct Inventory {
    /// Dimension read from the stopped save.
    pub dimension: Dimension,
    /// Counts across the selected records.
    pub counts: inspect::Report,
    /// Examples of corrupt, unsupported and orphaned inputs.
    pub issues: Vec<String>,
    /// Positions and stages of incomplete terrain.
    pub partials: Vec<String>,
    /// Missing terrain in compact horizontal runs.
    pub missing: Vec<String>,
}

/// Displayable metadata, coverage and bounded findings.
#[derive(Debug, Clone)]
pub struct Report {
    /// Version, settings and native layout.
    pub world: inspect::World,
    /// Effective geometry for a region or shape scan.
    pub area: Option<Selection>,
    /// Scanned dimensions, in Overworld, Nether, End order.
    pub results: Vec<Inventory>,
}

impl Report {
    /// A read error, unsupported payload or orphan needs attention.
    /// Empty terrain and recognized partial stages are valid findings.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.results.iter().any(|result| {
            let c = result.counts;
            c.corrupt > 0 || c.unsupported > 0 || c.orphaned > 0 || c.unresolved > 0
        })
    }
}

impl Request {
    pub(super) fn run(
        self,
        stop: &Cancellation,
        mut publish: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let world = inspect::discover(&self.world)?;
        let area = self.scope.area(&self.world)?;
        let limit = usize::from(self.limit.min(MAX_LIMIT));
        let mut results = Vec::new();
        for layout in &world.dimensions {
            let dimension = layout.dimension;
            if self
                .scope
                .dimension()
                .is_some_and(|selected| selected != dimension)
            {
                continue;
            }
            let mut result = Inventory {
                dimension,
                counts: inspect::Report::default(),
                issues: Vec::new(),
                partials: Vec::new(),
                missing: Vec::new(),
            };
            let mut progress = |counts: inspect::Report| {
                publish(Progress::Inspection {
                    dimension,
                    regions: counts.regions,
                    full: counts.full,
                    partial: counts.partial,
                });
            };
            progress(result.counts);
            result.counts = inspect::with_progress(
                &self.world,
                dimension,
                area.as_ref(),
                stop,
                |finding| result.record(&finding, limit),
                progress,
            )?;
            if let Some(area) = &area
                && result.counts.missing.is_some_and(|n| n > 0)
                && limit != 0
            {
                result.sample_gaps(&self.world, area, stop, limit)?;
            }
            results.push(result);
        }
        Ok(Report {
            world,
            area,
            results,
        })
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let settings = self.world.settings;
        writeln!(
            f,
            "Java {} (DataVersion {})",
            settings.version,
            settings.version.data_version()
        )?;
        writeln!(
            f,
            "Seed {}    Overworld preset {}    Structures {}",
            settings.seed, settings.preset, settings.structures
        )?;
        if let Some(area) = self.area {
            writeln!(
                f,
                "Scan {}    Chunk X {:?}    Chunk Z {:?}",
                area.shape(),
                area.x(),
                area.z()
            )?;
        }
        for result in &self.results {
            if let Some(layout) = self
                .world
                .dimensions
                .iter()
                .find(|layout| layout.dimension == result.dimension)
            {
                writeln!(
                    f,
                    "\n{}    {}",
                    result.dimension.label(),
                    layout.path.display()
                )?;
                let stores = layout
                    .stores
                    .iter()
                    .map(|s| s.directory())
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    f,
                    "Stores    {}",
                    if stores.is_empty() { "none" } else { &stores }
                )?;
            }
            result.fmt(f)?;
        }
        if self.has_errors() {
            write!(
                f,
                "Review the affected files before editing. Restore damaged files from a verified backup. No files changed."
            )
        } else {
            write!(f, "Inspection complete. No files changed.")
        }
    }
}
