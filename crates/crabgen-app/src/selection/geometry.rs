//! Exact strip projections at chunk or region granularity.
//!
//! Double all block coordinates. An odd size then has an integral center,
//! and tangent chunk edges can be excluded with integer arithmetic.
use super::{Error, Selection, Shape};
use crabgen_anvil::ChunkPos;

// Unit-radius vertices rounded to 12 decimal places. Each line runs
// south along the eastern outline. The western side is its reflection.
// At 60 million blocks per axis the largest interpolation products
// are below 10^33, within the i128 range.
const UNIT: i128 = 1_000_000_000_000;
const HALF: i128 = UNIT / 2;
const NORTH: [i128; 2] = [0, -UNIT];
const SOUTH: [i128; 2] = [0, UNIT];
const TRI: [i128; 2] = [866_025_403_784, HALF];
const PENT: [i128; 2] = [951_056_516_295, -309_016_994_375];
const FOOT: [i128; 2] = [587_785_252_292, 809_016_994_375];
const INSET: [i128; 2] = [363_271_264_003, 118_033_988_750];
const NOTCH: [i128; 2] = [0, 381_966_011_250];

#[derive(Debug, Clone, Copy)]
struct Edge([i128; 2], [i128; 2]);

fn outline(shape: Shape) -> &'static [Edge] {
    match shape {
        Shape::Triangle => &[Edge(NORTH, TRI)],
        Shape::Diamond => &[Edge(NORTH, [UNIT, 0]), Edge([UNIT, 0], SOUTH)],
        Shape::Pentagon => &[Edge(NORTH, PENT), Edge(PENT, FOOT)],
        Shape::Hexagon => &[
            Edge(NORTH, [TRI[0], -HALF]),
            Edge([TRI[0], -HALF], TRI),
            Edge(TRI, SOUTH),
        ],
        Shape::Star => &[
            Edge(NORTH, [224_513_988_290, PENT[1]]),
            Edge(PENT, INSET),
            Edge(INSET, FOOT),
        ],
        Shape::Square | Shape::Rectangle | Shape::Circle | Shape::Ellipse => &[],
    }
}

/// The polygon can be strictly inside its framing box along either
/// side and in the south. Compute the tight chunk bounds analytically.
pub(super) fn bounds(
    shape: Shape,
    [cx, cz]: [i32; 2],
    [width, depth]: [i32; 2],
) -> Result<[ChunkPos; 2], Error> {
    let edges = outline(shape);
    let far = |axis: usize| {
        edges
            .iter()
            .map(|edge| edge.0[axis].max(edge.1[axis]))
            .max()
            .unwrap_or(UNIT)
    };
    let coordinate = |center: i32, length: i32, ratio: i128, exclusive: bool| {
        let scaled = i128::from(center) * UNIT + i128::from(length) * ratio;
        i32::try_from((scaled - i128::from(exclusive)).div_euclid(32 * UNIT))
            .map_err(|_| Error::OutOfBounds)
    };
    Ok([
        ChunkPos::new(
            coordinate(cx, width, -far(0), false)?,
            coordinate(cz, depth, -UNIT, false)?,
        ),
        ChunkPos::new(
            coordinate(cx, width, far(0), true)?,
            coordinate(cz, depth, far(1), true)?,
        ),
    ])
}

impl Edge {
    // Project the part of this edge crossing the open Z strip. Choose
    // the extreme endpoint before dividing, preserving tangent cases.
    fn project(self, diameter: i128, [lo, hi]: [i128; 2], outer: bool) -> Option<i128> {
        let Self([x0, z0], [x1, z1]) = self;
        let north = lo.max(z0 * diameter);
        let south = hi.min(z1 * diameter);
        if north >= south {
            return None;
        }
        let z = if (x0 > x1) == outer { north } else { south };
        let dx = x0 * (z1 - z0) * diameter + (x1 - x0) * (z - z0 * diameter);
        // For an outer boundary, use the greatest integer strictly
        // less than dx. An inner notch uses floor(dx) instead.
        Some((dx - i128::from(outer)) / ((z1 - z0) * UNIT))
    }
}

fn polygon(shape: Shape, diameter: i32, strip: [i32; 2]) -> Option<[i32; 2]> {
    let depth = i128::from(diameter);
    let band = strip.map(|z| i128::from(z) * UNIT);
    let outer = outline(shape)
        .iter()
        .filter_map(|edge| edge.project(depth, band, true))
        .max()?;
    let inner = if shape == Shape::Star && band[0] > NOTCH[1] * depth {
        Edge(NOTCH, FOOT).project(depth, band, false)?
    } else {
        0
    };
    Some([i32::try_from(outer).ok()?, i32::try_from(inner).ok()?])
}

fn ellipse([width, depth]: [i32; 2], [lo, hi]: [i32; 2]) -> Option<i32> {
    let dz = i128::from(0.clamp(lo, hi));
    let depth2 = i128::from(depth).pow(2);
    // dx² D² + dz² W² < W² D². Subtract one before dividing to
    // exclude tangent edges even when the square root is integral.
    let limit = (depth2 - dz * dz) * i128::from(width).pow(2) - 1;
    if limit < 0 {
        return None;
    }
    let square = u64::try_from(limit / depth2).ok()?;
    i32::try_from(square.isqrt()).ok()
}

/// One inclusive interval and an optional missing interval between
/// the two southern star points. All positions are absolute.
pub(super) struct Span {
    first: i32,
    last: i32,
    gap_start: i32,
    gap_end: i32,
}

impl Selection {
    // first and last are inclusive chunk Z bounds, checked against the
    // selection before converting coordinates. `step` is the output grid
    // size in doubled blocks, 32 for chunks or 1024 for regions.
    pub(super) fn project(&self, first: i32, last: i32, step: i32) -> Option<Span> {
        let lo = first.max(self.bounds[0].z);
        let hi = last.min(self.bounds[1].z);
        if lo > hi {
            return None;
        }
        let [cx, cz] = self.doubled;
        let strip = [32 * lo - cz, 32 * (hi + 1) - cz];
        let [outer, inner] = match self.shape {
            Shape::Square | Shape::Rectangle => [self.size[0] - 1, 0],
            Shape::Circle | Shape::Ellipse => [ellipse(self.size, strip)?, 0],
            shape => polygon(shape, self.size[0], strip)?,
        };
        Some(Span {
            first: (cx - outer - 1).div_euclid(step),
            last: (cx + outer).div_euclid(step),
            gap_start: (cx - inner - 1).div_euclid(step) + 1,
            gap_end: (cx + inner).div_euclid(step) - 1,
        })
    }
}

impl Span {
    pub(super) fn count(&self) -> u64 {
        let gap = (self.gap_end - self.gap_start + 1).max(0);
        u64::from((self.last - self.first + 1 - gap).cast_unsigned())
    }

    pub(super) fn intersects(&self, lo: i32, hi: i32) -> bool {
        lo <= self.last && hi >= self.first && (lo < self.gap_start || hi > self.gap_end)
    }

    pub(super) fn mask(&self, west: i32) -> u32 {
        let bits = |first: i32, last: i32| {
            let lo = first.max(west);
            let hi = last.min(west + 31);
            if lo > hi {
                return 0;
            }
            (u32::MAX << (lo - west)) & (u32::MAX >> (west + 31 - hi))
        };
        bits(self.first, self.last) & !bits(self.gap_start, self.gap_end)
    }
}
