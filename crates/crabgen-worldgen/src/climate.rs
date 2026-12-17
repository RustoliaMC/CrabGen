//! Java Edition 26.3 and 26.4 multi-noise biome lookup.
//!
//! Use the report's original row order. Both parameters and samples use
//! temperature, humidity, continentalness, erosion, depth and weirdness,
//! in that order. The seventh parameter is the row's offset.
//!
//! ```
//! use crabgen_worldgen::climate::{Parameters, Resolver};
//!
//! let cold = Parameters::new([[-1.0, 0.0]; 6], 0.0)?;
//! let warm = Parameters::new([[0.0, 1.0]; 6], 0.0)?;
//! let resolver = Resolver::new(vec![cold, warm])?;
//! assert_eq!(resolver.sample([0.5; 6]), 1);
//! # Ok::<(), crabgen_worldgen::climate::Error>(())
//! ```

mod tree;

use std::fmt;
use tree::Node;

/// Failed validation of a multi-noise parameter table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The table contains no parameter rows.
    Empty,
    /// The zero-based axis has reversed endpoints or a value outside -2 to 2.
    Axis(usize),
    /// The offset must be between zero and one, inclusive.
    Offset,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty climate parameter table"),
            Self::Axis(index) => write!(f, "invalid climate interval on axis {index}"),
            Self::Offset => f.write_str("climate offset outside 0..=1"),
        }
    }
}

impl std::error::Error for Error {}

/// Multiply in binary32, then truncate toward zero as Java's float-to-long conversion does.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "matches Climate.quantizeCoord(float)"
)]
pub fn quantize(value: f32) -> i64 {
    (value * 10_000.0) as i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Interval {
    min: i64,
    max: i64,
}

impl Interval {
    fn distance<const MAX_BIAS: i64>(self, point: i64) -> i64 {
        // In 26.3 the upper endpoint is inclusive. In 26.4 it contributes
        // one even for a zero-width interval, including the offset axis.
        let above = point.wrapping_sub(self.max).wrapping_add(MAX_BIAS);
        if above > 0 {
            above
        } else {
            self.min.wrapping_sub(point).max(0)
        }
    }
}

/// One quantized parameter row, independent of the biome registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters([Interval; 7]);

impl Parameters {
    /// Quantize a row of the Java biome parameter report.
    /// Expand a scalar `v` to `[v, v]` and keep the offset separate.
    ///
    /// # Errors
    ///
    /// Rejects non-finite values, reversed intervals, endpoints outside
    /// `-2.0..=2.0` and offsets outside `0.0..=1.0`.
    pub fn new(axes: [[f32; 2]; 6], offset: f32) -> Result<Self, Error> {
        if !(0.0..=1.0).contains(&offset) {
            return Err(Error::Offset);
        }
        let offset = quantize(offset);
        let mut result = [Interval {
            min: offset,
            max: offset,
        }; 7];
        for (axis, [min, max]) in axes.into_iter().enumerate() {
            if !(-2.0..=2.0).contains(&min) || !(min..=2.0).contains(&max) {
                return Err(Error::Axis(axis));
            }
            result[axis] = Interval {
                min: quantize(min),
                max: quantize(max),
            };
        }
        Ok(Self(result))
    }

    fn distance<const MAX_BIAS: i64>(&self, point: &[i64; 7]) -> i64 {
        self.0
            .iter()
            .zip(point)
            .fold(0_i64, |sum, (interval, &coordinate)| {
                let delta = interval.distance::<MAX_BIAS>(coordinate);
                sum.wrapping_add(delta.wrapping_mul(delta))
            })
    }
}

/// Immutable nearest-neighbor index. Share this across jobs with identical tables.
#[derive(Debug)]
pub struct Resolver {
    rows: Vec<Parameters>,
    root: Node,
    upper: Upper,
}

#[derive(Debug, Clone, Copy)]
enum Upper {
    Inclusive,
    Exclusive,
}

impl Resolver {
    /// Build a Java 26.4 climate tree from parameter rows in report order.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Empty`] for an empty table.
    pub fn new(rows: Vec<Parameters>) -> Result<Self, Error> {
        Self::build(rows, Upper::Exclusive)
    }

    pub(crate) fn for_26_3(rows: Vec<Parameters>) -> Result<Self, Error> {
        Self::build(rows, Upper::Inclusive)
    }

    fn build(rows: Vec<Parameters>, upper: Upper) -> Result<Self, Error> {
        if rows.is_empty() {
            return Err(Error::Empty);
        }
        let root = Node::build(&rows);
        Ok(Self { rows, root, upper })
    }

    /// Return the original row index for a single independent sample.
    /// On a tie the first minimum encountered in the tree wins.
    #[must_use]
    pub fn sample(&self, sample: [f32; 6]) -> usize {
        self.cursor().sample(sample)
    }

    /// Start an ordered sequence with no previous match.
    #[must_use]
    pub fn cursor(&self) -> Cursor<'_> {
        Cursor {
            resolver: self,
            previous: None,
        }
    }
}

/// Ordered search history for a single deterministic sampling sequence.
///
/// The stock resolver retains its last row on equal distances. Carry this
/// state with the logical traversal rather than reusing it across worker jobs.
#[derive(Debug)]
pub struct Cursor<'a> {
    resolver: &'a Resolver,
    previous: Option<usize>,
}

impl Cursor<'_> {
    /// Return the nearest original row index and remember it for the next sample.
    pub fn sample(&mut self, sample: [f32; 6]) -> usize {
        match self.resolver.upper {
            Upper::Inclusive => self.search::<0>(sample),
            Upper::Exclusive => self.search::<1>(sample),
        }
    }

    // Keep the release dispatch outside the nearest-neighbor search. Both
    // the previous match and every bounding box use the same interval rule.
    fn search<const MAX_BIAS: i64>(&mut self, sample: [f32; 6]) -> usize {
        let mut point = [0; 7];
        point[..6].copy_from_slice(&sample.map(quantize));
        let mut best = self.previous.map_or((i64::MAX, 0), |index| {
            (
                self.resolver.rows[index].distance::<MAX_BIAS>(&point),
                index,
            )
        });
        self.resolver.root.search::<MAX_BIAS>(&point, &mut best);
        self.previous = Some(best.1);
        best.1
    }

    /// Forget the previous match before starting an unrelated sequence.
    pub fn reset(&mut self) {
        self.previous = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_endpoint_tie_depends_on_release() {
        let left = Parameters::new([[-1.0, 0.0]; 6], 0.0).unwrap();
        let right = Parameters::new([[0.0, 1.0]; 6], 0.0).unwrap();
        let old = Resolver::for_26_3(vec![left, right]).unwrap();
        let new = Resolver::new(vec![left, right]).unwrap();
        for (resolver, expected) in [(&old, 0), (&new, 1)] {
            let mut cursor = resolver.cursor();
            assert_eq!(cursor.sample([-0.5; 6]), 0);
            assert_eq!(cursor.sample([0.0; 6]), expected);
            assert_eq!(cursor.sample([0.5; 6]), 1);
            assert_eq!(cursor.sample([0.0; 6]), 1);
        }
    }
}
