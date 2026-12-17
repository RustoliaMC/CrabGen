//! Read-only shape plans for fresh areas and stopped vanilla saves.
//!
//! Existing terrain counts describe the requested dimension only. The
//! planner opens one region at a time and retains no chunk payloads.
mod stopped;
pub(super) use stopped::resolve;

use super::{Cancellation, Error};
use crate::{
    profile::{Dimension, WorldSettings},
    selection::{self, Selection, Shape, Size},
};
use std::{fmt, path::PathBuf};

/// One adjustment applied to the framing box after resolving the anchor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Adjustment {
    /// Retain the requested size.
    #[default]
    None,
    /// Add this many blocks on each edge.
    Expand(u32),
    /// Remove this many blocks on each edge.
    Contract(u32),
}

impl Adjustment {
    /// Adjust an already resolved selection.
    ///
    /// # Errors
    /// Rejects invalid sizes and extents outside the world.
    pub fn apply(self, area: Selection) -> Result<Selection, selection::Error> {
        match self {
            Self::None => Ok(area),
            Self::Expand(blocks) => area.expand(blocks),
            Self::Contract(blocks) => area.contract(blocks),
        }
    }
}

/// Anchor for planning an existing dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Explicit area, including one resolved from opposite corners.
    Area(Selection),
    /// Apply this outline and size at the saved spawn.
    Spawn {
        /// Requested outline.
        shape: Shape,
        /// Requested size in blocks.
        size: Size,
    },
    /// Fit this outline to the dimension's saved border.
    Border(Shape),
}

/// A read-only selection request. Saved dimensions inherit world settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Preview a resolved area without opening a world.
    Area {
        /// Requested membership.
        area: Selection,
        /// Optional resolved profile and selected dimension.
        world: Option<(WorldSettings, Dimension)>,
    },
    /// Consult a stopped vanilla world and classify selected terrain slots.
    Existing {
        /// Directory containing level.dat.
        path: PathBuf,
        /// Coordinates always refer to this dimension.
        dimension: Dimension,
        /// How to resolve the framing box.
        anchor: Anchor,
        /// Change in size after resolving the anchor.
        adjustment: Adjustment,
    },
}

/// Terrain slots in the requested area of a stopped world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    /// Stopped save consulted by the planner.
    pub path: PathBuf,
    /// Structurally validated full terrain records.
    pub full: u64,
    /// Occupied slots at a known earlier generation stage.
    pub partial: u64,
    /// Requested slots with no terrain record.
    pub missing: u64,
}

/// Resolved geometric plan, ready to present without more I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Resolved dimensions, center and shape.
    pub area: Selection,
    /// Number of requested chunks.
    pub chunks: u64,
    /// Number of requested terrain regions.
    pub regions: u64,
    /// Resolved world and dimension, when provided.
    pub world: Option<(WorldSettings, Dimension)>,
    /// Existing terrain coverage, only for a stopped save.
    pub existing: Option<Existing>,
}

impl Request {
    /// Resolve and count the requested area. The supplied world must stay
    /// stopped throughout the operation. No files are created or changed.
    ///
    /// # Errors
    /// Stops on cancellation, unsupported or corrupt save data, read
    /// failures, incompatible anchors or invalid geometry.
    pub fn run(self, stop: &Cancellation) -> Result<Report, Error> {
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        let (area, world, path) = match self {
            Self::Area { area, world } => (area, world, None),
            Self::Existing {
                path,
                dimension,
                anchor,
                adjustment,
            } => {
                let (area, settings) = stopped::resolve(&path, dimension, anchor)?;
                (
                    adjustment.apply(area)?,
                    Some((settings, dimension)),
                    Some((path, dimension)),
                )
            }
        };
        let chunks = area.chunk_count();
        let regions = area.region_count();
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        let existing = path
            .map(|(path, dimension)| stopped::coverage(path, dimension, &area, chunks, stop))
            .transpose()?;
        Ok(Report {
            area,
            chunks,
            regions,
            world,
            existing,
        })
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [width, depth] = self.area.dimensions();
        let [x, z] = self.area.center();
        writeln!(f, "Shape {}", self.area.shape())?;
        writeln!(f, "{width} × {depth} blocks centered at ({x}, {z})")?;
        writeln!(
            f,
            "Chunk X {:?}    Chunk Z {:?}",
            self.area.x(),
            self.area.z()
        )?;
        writeln!(f, "{} chunks in {} regions", self.chunks, self.regions)?;
        if let Some((settings, dimension)) = self.world {
            writeln!(
                f,
                "Java {} (DataVersion {})",
                settings.version,
                settings.version.data_version()
            )?;
            writeln!(f, "Seed {}    Dimension {dimension}", settings.seed)?;
            writeln!(
                f,
                "Overworld preset {}    Structures {}",
                settings.preset, settings.structures
            )?;
        }
        if let Some(existing) = &self.existing {
            writeln!(f, "Stopped world {}", existing.path.display())?;
            writeln!(
                f,
                "Terrain    Full {}    Partial {}    Missing {}",
                existing.full, existing.partial, existing.missing
            )?;
            if existing.partial > 0 {
                writeln!(f, "Review partial records before expansion.")?;
            }
        }
        write!(f, "Supporting work, time and disk estimates unavailable")
    }
}
