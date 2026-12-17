//! Java Edition interpolation in 26.3 and linear upscaling in 26.4.
//!
//! Both grids used by the normal Overworld use `interpolate_linear` on
//! every axis. Other interpolation modes are outside this sampler's scope.
//! The integration test compares the result with vanilla's `UpscaleFunction`
//! applied to seeded blended terrain, including asymmetric and negative cells.

use std::{error::Error, fmt};

/// One axis has a cell size outside the 26.4 codec range of 1 to 64 blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCellSize {
    /// Name of the first invalid axis, in X, Y, Z order.
    pub axis: char,
    /// Supplied length in blocks.
    pub size: i32,
}

impl fmt::Display for InvalidCellSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} cell size {} outside 1..=64", self.axis, self.size)
    }
}

impl Error for InvalidCellSize {}

/// A trilinear density grid anchored at the block origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    sizes: [i32; 3],
}

/// A single vertical line through one grid cell of a contiguous volume.
/// The two horizontal interpolations are reusable until X, Z or the Y cell changes.
#[derive(Debug, Clone, Copy)]
pub struct VerticalCell {
    start: [i32; 3],
    height: i32,
    low: f32,
    step: f32,
}

impl VerticalCell {
    // InterpolatedFunction.fillCell rounds after each addition. The stock
    // Overworld volume starts on a cell boundary even at negative Y.
    pub(crate) fn accumulated(self, [x, y, z]: [i32; 3]) -> Option<f32> {
        let [left, bottom, near] = self.start;
        let offset = y.wrapping_sub(bottom);
        if left != x || near != z || !(0..self.height).contains(&offset) {
            return None;
        }
        Some(self.advance(offset))
    }

    fn advance(self, offset: i32) -> f32 {
        let mut value = self.low;
        for _ in 0..offset {
            value += self.step;
        }
        value
    }

    /// Return the exact volume value, or `None` outside this line's half-open cell.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "Y offset is in 0..64")]
    pub fn get(self, [x, y, z]: [i32; 3]) -> Option<f32> {
        let [left, bottom, near] = self.start;
        let offset = y.wrapping_sub(bottom);
        if left != x || near != z || !(0..self.height).contains(&offset) {
            return None;
        }
        if self.height == 1 {
            return Some(self.low);
        }
        Some(self.low + self.step * offset as f32)
    }
}

impl Grid {
    // The scalar 26.3 operation is Mth.lerp3 in X, Y, Z order.
    pub(crate) fn interpolated_value(
        self,
        [x, y, z]: [i32; 3],
        mut eval: impl FnMut(i32, i32, i32) -> f32,
    ) -> f32 {
        let [dx, dy, dz] = self.sizes;
        let xs = Span::new(x, dx);
        let ys = Span::new(y, dy);
        let zs = Span::new(z, dz);
        if [x, y, z] == [xs.low, ys.low, zs.low] {
            return eval(x, y, z);
        }
        zs.linear(|w| ys.linear(|v| xs.linear(|u| eval(u, v, w))))
    }

    // Unit-stride 26.3 volumes blend Z before X, then step through Y.
    // The selected profiles only use power-of-two cell sizes.
    pub(crate) fn interpolated_cell(
        self,
        [x, y, z]: [i32; 3],
        mut eval: impl FnMut(i32, i32, i32) -> f32,
    ) -> (f32, VerticalCell) {
        let [dx, dy, dz] = self.sizes;
        let xs = Span::new(x, dx);
        let ys = Span::new(y, dy);
        let zs = Span::new(z, dz);
        let mut plane = |v| xs.linear(|u| zs.linear(|w| eval(u, v, w)));
        let [bottom, top] = ys.ends();
        let low = plane(bottom);
        let step = if dy == 1 {
            0.0
        } else {
            (plane(top) - low) * ys.fractions().1.recip()
        };
        let cell = VerticalCell {
            start: [x, bottom, z],
            height: dy,
            low,
            step,
        };
        (cell.advance(ys.offset), cell)
    }

    /// Sets the distances between neighboring samples in X, Y, Z order.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidCellSize`] for a length outside `1..=64`.
    pub fn new(sizes: [i32; 3]) -> Result<Self, InvalidCellSize> {
        for (axis, size) in ['x', 'y', 'z'].into_iter().zip(sizes) {
            if !(1..=64).contains(&size) {
                return Err(InvalidCellSize { axis, size });
            }
        }
        Ok(Self { sizes })
    }

    /// Returns the grid spacing in blocks in X, Y, Z order.
    #[must_use]
    pub const fn sizes(self) -> [i32; 3] {
        self.sizes
    }

    /// Samples one position as part of a contiguous, unit-stride 3D volume.
    ///
    /// Use this path for the 16 × 384 × 16 Overworld terrain buffer. Vanilla
    /// rounds the Y step before multiplying by the local offset. If Y has a
    /// cell size of one, the step optimization applies to Z instead. These
    /// results may differ from [`Self::sample`] even at identical coordinates.
    ///
    /// `eval` should return the cached corner value at the requested block.
    /// Each call fetches at most eight corners. An axis of size one needs
    /// only its current coordinate. The caller supplies the upper neighboring
    /// grid plane for each coarser axis, including at chunk boundaries.
    ///
    /// The equivalent Java volume spans at least two blocks on each axis.
    /// Single-column and subsampled volumes can use different axis plans.
    #[must_use]
    pub fn sample_in_volume(
        self,
        x: i32,
        y: i32,
        z: i32,
        mut eval: impl FnMut(i32, i32, i32) -> f32,
    ) -> f32 {
        let [dx, dy, dz] = self.sizes;
        let xs = Span::new(x, dx);
        let ys = Span::new(y, dy);
        let zs = Span::new(z, dz);
        ys.interpolate(true, |v| {
            zs.interpolate(dy == 1, |w| xs.interpolate(false, |u| eval(u, v, w)))
        })
    }

    /// Compute a volume value and the rounded Y step shared by its cell.
    /// Use the returned line only for further samples of the same input.
    /// This is useful for walking a whole vertical column in either direction.
    #[must_use]
    pub fn vertical_cell(
        self,
        [x, y, z]: [i32; 3],
        mut eval: impl FnMut(i32, i32, i32) -> f32,
    ) -> (f32, VerticalCell) {
        let [dx, dy, dz] = self.sizes;
        let xs = Span::new(x, dx);
        let ys = Span::new(y, dy);
        let zs = Span::new(z, dz);
        let mut plane = |v| zs.interpolate(dy == 1, |w| xs.interpolate(false, |u| eval(u, v, w)));
        let [bottom, top] = ys.ends();
        let low = plane(bottom);
        let (offset, height) = ys.fractions();
        let (value, step) = if dy == 1 {
            (low, 0.0)
        } else {
            let step = (plane(top) - low) * height.recip();
            (low + step * offset, step)
        };
        (
            value,
            VerticalCell {
                start: [x, bottom, z],
                height: dy,
                low,
                step,
            },
        )
    }

    /// Samples a density at block coordinates using the 26.4 scalar path.
    ///
    /// A grid vertex needs only one evaluation. Otherwise all eight corners
    /// are visited in ascending X, then Z, then Y order, with Y varying
    /// fastest. Coordinates at the signed integer limits wrap as in Java.
    /// The two products per axis round separately, reducing X before Z and Y.
    ///
    /// ```
    /// use crabgen_worldgen::upscale::Grid;
    ///
    /// let grid = Grid::new([4, 8, 4])?;
    /// let halfway = grid.sample(-2, 0, 0, |x, _, _| if x < 0 { 0.0 } else { 1.0 });
    /// assert_eq!(halfway.to_bits(), 0.5_f32.to_bits());
    /// # Ok::<(), crabgen_worldgen::upscale::InvalidCellSize>(())
    /// ```
    #[must_use]
    pub fn sample(self, x: i32, y: i32, z: i32, mut eval: impl FnMut(i32, i32, i32) -> f32) -> f32 {
        let [dx, dy, dz] = self.sizes;
        let xs = Span::new(x, dx);
        let ys = Span::new(y, dy);
        let zs = Span::new(z, dz);
        if [x, y, z] == [xs.low, ys.low, zs.low] {
            return eval(x, y, z);
        }
        let [left, right] = xs
            .ends()
            .map(|u| zs.ends().map(|w| ys.ends().map(|v| eval(u, v, w))));
        let [bottom, top] = [0, 1].map(|j| {
            let [near, far] = [0, 1].map(|k| xs.combine(left[k][j], right[k][j]));
            zs.combine(near, far)
        });
        ys.combine(bottom, top)
    }
}

/// One enclosing interval and the weight of its upper endpoint.
struct Span {
    low: i32,
    size: i32,
    offset: i32,
}

impl Span {
    fn new(block: i32, size: i32) -> Self {
        let offset = block.rem_euclid(size);
        Self {
            low: block.wrapping_sub(offset),
            size,
            offset,
        }
    }

    fn ends(&self) -> [i32; 2] {
        [self.low, self.low.wrapping_add(self.size)]
    }

    #[expect(clippy::cast_precision_loss, reason = "Both operands are in 0..=64")]
    fn fractions(&self) -> (f32, f32) {
        (self.offset as f32, self.size as f32)
    }

    fn linear(&self, mut eval: impl FnMut(i32) -> f32) -> f32 {
        let (offset, size) = self.fractions();
        let [first, last] = self.ends();
        let low = eval(first);
        if self.offset == 0 {
            return low;
        }
        low + (offset / size) * (eval(last) - low)
    }

    fn combine(&self, low: f32, high: f32) -> f32 {
        let (offset, size) = self.fractions();
        let weight = offset / size;
        (1.0 - weight) * low + weight * high
    }

    fn interpolate(&self, use_step: bool, mut eval: impl FnMut(i32) -> f32) -> f32 {
        let [first, last] = self.ends();
        let low = eval(first);
        if self.size == 1 {
            return low;
        }
        let high = eval(last);
        if use_step {
            let (offset, size) = self.fractions();
            let step = (high - low) * size.recip();
            low + step * offset
        } else {
            self.combine(low, high)
        }
    }
}
