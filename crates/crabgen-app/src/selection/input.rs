//! Checked conversions from user-facing lengths and anchors.
use super::{Error, Selection, Shape};
use crate::WORLD_LIMIT;
use std::{fmt, str::FromStr};

impl FromStr for Shape {
    type Err = Error;
    fn from_str(input: &str) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|shape| input.trim().eq_ignore_ascii_case(shape.name()))
            .ok_or(Error::Shape)
    }
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One full or half size in **blocks**. Each axis must resolve to a
/// positive full extent. Independent axes are for rectangles and ellipses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    /// Full length on both axes.
    Side(u32),
    /// Half length on both axes.
    Radius(u32),
    /// Full X width and Z depth.
    Dimensions([u32; 2]),
    /// Half X width and half Z depth.
    Radii([u32; 2]),
}

impl Size {
    pub(super) fn dimensions(self) -> Result<[u32; 2], Error> {
        let twice = |value: u32| value.checked_mul(2).ok_or(Error::Overflow);
        match self {
            Self::Side(n) => Ok([n; 2]),
            Self::Radius(n) => Ok([twice(n)?; 2]),
            Self::Dimensions(values) => Ok(values),
            Self::Radii([x, z]) => Ok([twice(x)?, twice(z)?]),
        }
    }
}

/// Parse a positive block length. Bare numbers and `b` denote blocks,
/// `c` denotes 16-block chunks and `k` denotes 1000 blocks. Decimal
/// input is accepted only when the result is a whole number of blocks.
///
/// # Errors
/// Rejects invalid syntax, zero, fractional blocks and numeric overflow.
/// World bounds are checked when resolving a selection.
///
/// ```
/// use crabgen_app::selection::parse_size;
/// assert_eq!(parse_size("10k")?, parse_size("625c")?);
/// assert_eq!(parse_size("0.25c")?, 4);
/// # Ok::<(), crabgen_app::selection::Error>(())
/// ```
pub fn parse_size(text: &str) -> Result<u32, Error> {
    let text = text.trim();
    let factor = match text.as_bytes().last() {
        Some(b'b' | b'B') => 1,
        Some(b'c' | b'C') => 16,
        Some(b'k' | b'K') => 1000,
        Some(b'0'..=b'9') => return decimal(text, 1),
        _ => return Err(Error::Size),
    };
    decimal(&text[..text.len() - 1], factor)
}

fn decimal(text: &str, factor: u32) -> Result<u32, Error> {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) if !fraction.is_empty() => (whole, fraction.trim_end_matches('0')),
        Some(_) => return Err(Error::Size),
        None => (text, ""),
    };
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(Error::Size);
    }
    let mut blocks = whole
        .parse::<u32>()
        .ok()
        .and_then(|value| value.checked_mul(factor))
        .ok_or(Error::Overflow)?;
    if !fraction.is_empty() {
        // The longest exact fractional suffix is 1/16 chunk = 0.0625c.
        if fraction.len() > 4 {
            return Err(Error::Size);
        }
        let divisor = 10_u32.pow(u32::try_from(fraction.len()).map_err(|_| Error::Size)?);
        let scaled = fraction.parse::<u32>().map_err(|_| Error::Size)? * factor;
        if !scaled.is_multiple_of(divisor) {
            return Err(Error::Size);
        }
        blocks = blocks
            .checked_add(scaled / divisor)
            .ok_or(Error::Overflow)?;
    }
    if blocks == 0 {
        Err(Error::Empty)
    } else {
        Ok(blocks)
    }
}

impl Selection {
    /// Center on the X and Z of a spawn position resolved in this dimension.
    /// No save files are read by this method.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::centered`].
    pub fn spawn(shape: Shape, [x, _, z]: [i32; 3], size: Size) -> Result<Self, Error> {
        Self::centered(shape, [x, z], size)
    }

    /// Fit the shape in the box between two **inclusive** opposite blocks.
    /// The axes are normalized independently, so either diagonal is valid.
    ///
    /// # Errors
    /// Rejects out-of-world blocks and incompatible independent axes.
    pub fn corners(shape: Shape, a: [i32; 2], b: [i32; 2]) -> Result<Self, Error> {
        let axis = |first: i32, second: i32| {
            let lo = first.min(second);
            let hi = first.max(second);
            if i64::from(lo) < -WORLD_LIMIT || i64::from(hi) >= WORLD_LIMIT {
                return Err(Error::OutOfBounds);
            }
            let size = hi - lo + 1;
            Ok((lo + size / 2, size.cast_unsigned()))
        };
        let (x, width) = axis(a[0], b[0])?;
        let (z, depth) = axis(a[1], b[1])?;
        Self::centered(shape, [x, z], Size::Dimensions([width, depth]))
    }

    /// Fit a shape to a resolved, stationary border. Round the lower edges
    /// down and upper edges up to include every intersected block.
    ///
    /// # Errors
    /// Rejects non-finite or empty borders, world-limit violations and
    /// unequal rounded axes for shapes requiring a single extent.
    pub fn border(shape: Shape, center: [f64; 2], diameter: f64) -> Result<Self, Error> {
        if !diameter.is_finite() || diameter <= 0.0 || center.iter().any(|n| !n.is_finite()) {
            return Err(Error::Border);
        }
        let limit = f64::from(i32::try_from(WORLD_LIMIT).map_err(|_| Error::OutOfBounds)?);
        let axis = |value: f64| {
            let lo = value - diameter / 2.0;
            let hi = value + diameter / 2.0;
            if lo >= hi {
                return Err(Error::Border);
            }
            if lo < -limit || hi > limit {
                return Err(Error::OutOfBounds);
            }
            #[expect(
                clippy::cast_possible_truncation,
                reason = "finite rounded bounds within the validated world limit"
            )]
            let edges = (lo.floor() as i32, hi.ceil() as i32 - 1);
            Ok(edges)
        };
        let (x0, x1) = axis(center[0])?;
        let (z0, z1) = axis(center[1])?;
        Self::corners(shape, [x0, z0], [x1, z1])
    }

    /// Grow all four edges of the framing box by this many blocks.
    ///
    /// # Errors
    /// Rejects arithmetic overflow and out-of-world results.
    pub fn expand(&self, amount: u32) -> Result<Self, Error> {
        self.resize(amount, u32::checked_add, Error::Overflow)
    }

    /// Shrink all four edges of the framing box by this many blocks.
    ///
    /// # Errors
    /// Rejects an empty or inverted result.
    pub fn contract(&self, amount: u32) -> Result<Self, Error> {
        self.resize(amount, u32::checked_sub, Error::Empty)
    }

    fn resize(
        &self,
        amount: u32,
        change: fn(u32, u32) -> Option<u32>,
        error: Error,
    ) -> Result<Self, Error> {
        let delta = amount.checked_mul(2).ok_or(error)?;
        let [x, z] = self.dimensions();
        Self::centered(
            self.shape(),
            self.center(),
            Size::Dimensions([
                change(x, delta).ok_or(error)?,
                change(z, delta).ok_or(error)?,
            ]),
        )
    }
}
