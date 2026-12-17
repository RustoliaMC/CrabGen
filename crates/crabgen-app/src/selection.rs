//! Checked selections in the block coordinates of a single dimension.
//!
//! Shapes choose membership. [Region traversal](crate::traversal) controls
//! the order of work. Chunk edges or points merely touching a shape are
//! excluded. All other intersections contribute the entire chunk.
//!
//! ```
//! use crabgen_app::selection::{Selection,Shape,Size,parse_size};
//! let area = Selection::centered(Shape::Circle, [0,0], Size::Radius(parse_size("2c")?))?;
//! assert_eq!(area.chunk_count(),16);
//! let count:u64 = area.regions().map(|mask| u64::from(mask.chunk_count())).sum();
//! assert_eq!(count,area.chunk_count());
//! # Ok::<(),crabgen_app::selection::Error>(())
//! ```

mod geometry;
mod input;

use crate::{
    WORLD_LIMIT,
    traversal::{self, RegionMask},
};
use crabgen_anvil::{ChunkPos, RegionPos};
pub use input::{Size, parse_size};
use std::{iter::FusedIterator, ops::RangeInclusive};

/// Supported outlines. Polygon vertices lie on the framing circle, with
/// one vertex facing north (negative Z). A star has five outer points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Equal sides aligned to X and Z.
    #[default]
    Square,
    /// Independent X width and Z depth.
    Rectangle,
    /// Disk inscribed in a square.
    Circle,
    /// Disk stretched to the given width and depth.
    Ellipse,
    /// Equilateral triangle.
    Triangle,
    /// Square rotated 45 degrees.
    Diamond,
    /// Regular pentagon.
    Pentagon,
    /// Regular hexagon.
    Hexagon,
    /// Filled five-pointed star with the inner pentagon included.
    Star,
}

impl Shape {
    /// Every supported outline in presentation order.
    pub const ALL: [Self; 9] = [
        Self::Square,
        Self::Rectangle,
        Self::Circle,
        Self::Ellipse,
        Self::Triangle,
        Self::Diamond,
        Self::Pentagon,
        Self::Hexagon,
        Self::Star,
    ];

    /// Lowercase spelling for command input and display.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Rectangle => "rectangle",
            Self::Circle => "circle",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::Diamond => "diamond",
            Self::Pentagon => "pentagon",
            Self::Hexagon => "hexagon",
            Self::Star => "star",
        }
    }

    /// Whether the shape accepts two different extents.
    #[must_use]
    pub const fn independent_axes(self) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse)
    }
}

/// A malformed selection or unsupported extent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Unknown shape name.
    #[error("unknown selection shape")]
    Shape,
    /// A malformed size or a length with a fractional block.
    #[error("expected a positive whole block length, optionally using b, c or k units")]
    Size,
    /// A side is zero or a contraction erased the selection.
    #[error("selection width and depth must both be positive")]
    Empty,
    /// A numeric size or adjustment cannot be represented.
    #[error("selection length overflow")]
    Overflow,
    /// A fixed-aspect shape was given unequal width and depth.
    #[error("{0} requires equal width and depth")]
    Unequal(Shape),
    /// An anchor or extent lies beyond the supported dimension.
    #[error("selection extends beyond the supported world bounds")]
    OutOfBounds,
    /// Border values are non-finite or have no measurable extent.
    #[error("border requires finite coordinates and a positive diameter")]
    Border,
}

/// A validated geometric selection with tight inclusive chunk bounds.
/// No per-chunk or per-region storage is allocated during construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Selection {
    shape: Shape,
    doubled: [i32; 2],
    size: [i32; 2],
    bounds: [ChunkPos; 2],
}

impl Selection {
    /// Resolve an explicit block center and size. On each axis with center
    /// C and full width W, the framing box starts at C − floor(W / 2)
    /// and covers W blocks. A radius resolves to twice as many blocks.
    ///
    /// # Errors
    /// Rejects empty, overflowing, out-of-world and incompatible sizes.
    pub fn centered(shape: Shape, center: [i32; 2], size: Size) -> Result<Self, Error> {
        let [width, depth] = size.dimensions()?;
        if width == 0 || depth == 0 {
            return Err(Error::Empty);
        }
        if width != depth && !shape.independent_axes() {
            return Err(Error::Unequal(shape));
        }
        let axis = |coordinate: i32, length: u32| {
            let length = i64::from(length);
            let start = i64::from(coordinate) - length / 2;
            if start < -WORLD_LIMIT || start + length > WORLD_LIMIT {
                return Err(Error::OutOfBounds);
            }
            Ok((
                i32::try_from(2 * start + length).map_err(|_| Error::Overflow)?,
                i32::try_from(length).map_err(|_| Error::Overflow)?,
            ))
        };
        let (cx, width) = axis(center[0], width)?;
        let (cz, depth) = axis(center[1], depth)?;
        let doubled = [cx, cz];
        let size = [width, depth];
        Ok(Self {
            shape,
            doubled,
            size,
            bounds: geometry::bounds(shape, doubled, size)?,
        })
    }

    /// Requested outline.
    #[must_use]
    pub const fn shape(&self) -> Shape {
        self.shape
    }

    /// Resolved X and Z block anchor. For an odd width the geometric
    /// center lies half a block east or south of the integer anchor.
    #[must_use]
    pub fn center(&self) -> [i32; 2] {
        self.doubled.map(|v| v.div_euclid(2))
    }

    /// Full width and depth in blocks of the framing box.
    #[must_use]
    pub fn dimensions(&self) -> [u32; 2] {
        self.size.map(i32::cast_unsigned)
    }

    /// Inclusive chunk X bounds, possibly with holes within individual rows.
    #[must_use]
    pub fn x(&self) -> RangeInclusive<i32> {
        self.bounds[0].x..=self.bounds[1].x
    }

    /// Inclusive chunk Z bounds.
    #[must_use]
    pub fn z(&self) -> RangeInclusive<i32> {
        self.bounds[0].z..=self.bounds[1].z
    }

    /// Test an absolute chunk position in constant time.
    #[must_use]
    pub fn contains(&self, chunk: ChunkPos) -> bool {
        self.project(chunk.z, chunk.z, 32)
            .is_some_and(|span| span.intersects(chunk.x, chunk.x))
    }

    /// Exact requested count in constant space. Rectangles and squares
    /// take constant time. Other shapes take one projection per chunk row
    /// (at most 3,749,998 rows), independent of the width.
    #[must_use]
    pub fn chunk_count(&self) -> u64 {
        self.count(1)
    }

    /// Count nonempty regions. Nonrectangular shapes take at most one
    /// projection per region row.
    #[must_use]
    pub fn region_count(&self) -> u64 {
        self.count(32)
    }

    fn count(&self, scale: i32) -> u64 {
        let [lo, hi] = self.bounds;
        let first = lo.z.div_euclid(scale);
        let last = hi.z.div_euclid(scale);
        if matches!(self.shape, Shape::Square | Shape::Rectangle) {
            let width = lo.x.div_euclid(scale).abs_diff(hi.x.div_euclid(scale)) + 1;
            return u64::from(width) * u64::from(first.abs_diff(last) + 1);
        }
        (first..=last)
            .filter_map(|row| self.project(row * scale, (row + 1) * scale - 1, 32 * scale))
            .map(|span| span.count())
            .sum()
    }

    /// Return the 32 local Z rows for a region. Bit zero is local X zero.
    /// A region outside this selection yields all-zero rows.
    #[must_use]
    pub fn rows(&self, region: RegionPos) -> [u32; 32] {
        let mut rows = [0; 32];
        let west = region.x() * 32;
        let north = region.z() * 32;
        for (row, z) in rows.iter_mut().zip(north..=north + 31) {
            if let Some(span) = self.project(z, z, 32) {
                *row = span.mask(west);
            }
        }
        rows
    }

    pub(crate) fn intersects_regions(&self, lo: RegionPos, hi: RegionPos) -> bool {
        self.project(lo.z() * 32, hi.z() * 32 + 31, 1024)
            .is_some_and(|span| span.intersects(lo.x(), hi.x()))
    }

    /// Stream only nonempty masks in the shared region-aligned Hilbert
    /// order. Empty subtrees are pruned before visiting their regions.
    pub fn regions(&self) -> impl FusedIterator<Item = RegionMask> + use<> {
        let selection = *self;
        let [first, last] = self.bounds.map(ChunkPos::region);
        traversal::clipped_hilbert(
            first,
            last,
            move |lo, hi| selection.intersects_regions(lo, hi),
            move |region| selection.rows(region),
        )
    }
}
