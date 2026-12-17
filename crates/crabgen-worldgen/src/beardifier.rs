//! Structure terrain adjustments for the Java Edition Overworld.
//!
//! A [`Beardifier`] holds the pieces and junctions already selected for a
//! target chunk. Sampling a block returns the value of the `beardifier`
//! density node. Selection, structure placement and the enclosing density
//! expression belong to the caller.

use std::sync::LazyLock;

mod inputs;
pub use inputs::{Inputs, InvalidChunk, SelectedPiece};

#[cfg(test)]
mod tests;

/// Terrain adjustment associated with a structure start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Adjustment {
    /// No influence from the box.
    None,
    /// Add density near the ground plane.
    Bury,
    /// Shape density around the piece's ground plane.
    BeardThin,
    /// Extend the vertical influence through the height of the piece.
    BeardBox,
    /// Add density around all faces of the box.
    Encapsulate,
}

/// An inclusive bounding box with at least one inverted axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid structure bounds from {min:?} to {max:?}")]
pub struct InvalidBox {
    /// Supplied minimum X, Y and Z.
    pub min: [i32; 3],
    /// Supplied maximum X, Y and Z.
    pub max: [i32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bounds {
    min: [i32; 3],
    max: [i32; 3],
}

impl Bounds {
    fn new(min: [i32; 3], max: [i32; 3]) -> Result<Self, InvalidBox> {
        if (0..3).any(|i| min[i] > max[i]) {
            return Err(InvalidBox { min, max });
        }
        Ok(Self { min, max })
    }

    fn union(self, other: Self) -> Self {
        Self {
            min: std::array::from_fn(|i| self.min[i].min(other.min[i])),
            max: std::array::from_fn(|i| self.max[i].max(other.max[i])),
        }
    }

    fn contains(self, point: [i32; 3]) -> bool {
        (0..3).all(|i| self.min[i] <= point[i] && point[i] <= self.max[i])
    }
}

/// One rigid piece with inclusive block bounds and a ground offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rigid {
    bounds: Bounds,
    adjustment: Adjustment,
    ground: i32,
}

impl Rigid {
    /// Build a piece in absolute X, Y, Z coordinates. The signed ground
    /// delta is measured in blocks from the minimum Y of the box.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidBox`] if any minimum exceeds its maximum.
    pub fn new(
        min: [i32; 3],
        max: [i32; 3],
        adjustment: Adjustment,
        ground_delta: i32,
    ) -> Result<Self, InvalidBox> {
        Ok(Self::from_bounds(
            Bounds::new(min, max)?,
            adjustment,
            ground_delta,
        ))
    }

    fn from_bounds(bounds: Bounds, adjustment: Adjustment, ground_delta: i32) -> Self {
        Self {
            bounds,
            adjustment,
            ground: bounds.min[1].wrapping_add(ground_delta),
        }
    }

    fn contribution(self, [x, y, z]: [i32; 3]) -> f32 {
        let Bounds { min, max } = self.bounds;
        let dx = distance(x, min[0], max[0]);
        let dz = distance(z, min[2], max[2]);
        let dy = y.wrapping_sub(self.ground);
        match self.adjustment {
            Adjustment::None => 0.0,
            Adjustment::Bury => bury(dx, dy, dz, 1.0),
            Adjustment::BeardThin => beard(dx, dy, dz, dy) * 0.8,
            Adjustment::BeardBox => {
                // Vertical distance to the box selects the kernel row, but
                // the signed height above ground still determines the weight.
                let vertical = distance(y, self.ground, max[1]);
                beard(dx, vertical, dz, dy) * 0.8
            }
            Adjustment::Encapsulate => {
                let vertical = distance(y, min[1], max[1]);
                bury(dx, vertical, dz, 0.5) * 0.8
            }
        }
    }
}

fn distance(value: i32, min: i32, max: i32) -> i32 {
    0.max(min.wrapping_sub(value)).max(value.wrapping_sub(max))
}

/// An ordered, immutable set of structure influences for one chunk.
///
/// ```
/// use crabgen_worldgen::beardifier::{Adjustment, Beardifier, Rigid};
///
/// let piece = Rigid::new([-2, 60, 3], [4, 67, 8], Adjustment::Bury, 1)?;
/// let density = Beardifier::new(vec![piece], vec![]);
/// assert_eq!(density.sample([0, 61, 5]).to_bits(), 1.0_f32.to_bits());
/// assert_eq!(density.sample([0, 73, 5]).to_bits(), 0.0_f32.to_bits());
/// # Ok::<(), crabgen_worldgen::beardifier::InvalidBox>(())
/// ```
#[derive(Debug, Default)]
pub struct Beardifier {
    pieces: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
    affected: Option<Bounds>,
}

impl Beardifier {
    /// Use the ordered pieces and jigsaw sources selected for this chunk.
    /// Each source is `[source_x, source_ground_y, source_z]` in blocks.
    /// Neither list is sorted or deduplicated.
    #[must_use]
    pub fn new(pieces: Vec<Rigid>, junctions: Vec<[i32; 3]>) -> Self {
        let boxes = pieces.iter().map(|p| p.bounds);
        let points = junctions.iter().map(|&p| Bounds { min: p, max: p });
        let affected = boxes
            .chain(points)
            .reduce(Bounds::union)
            .map(|bounds| Bounds {
                min: bounds.min.map(|v| v.saturating_sub(24)),
                max: bounds.max.map(|v| v.saturating_add(24)),
            });
        Self {
            pieces,
            junctions,
            affected,
        }
    }

    /// True when there are no pieces or junctions to evaluate.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.affected.is_none()
    }

    /// Evaluate at absolute block coordinates in X, Y, Z order.
    #[must_use]
    pub fn sample(&self, at: [i32; 3]) -> f32 {
        if !self.affected.is_some_and(|bounds| bounds.contains(at)) {
            return 0.0;
        }
        let mut sum = 0.0;
        for piece in &self.pieces {
            sum += piece.contribution(at);
        }
        for &[x, y, z] in &self.junctions {
            let dx = at[0].wrapping_sub(x);
            let dy = at[1].wrapping_sub(y);
            let dz = at[2].wrapping_sub(z);
            sum += beard(dx, dy, dz, dy) * 0.4;
        }
        sum
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Java converts block deltas to float before measuring distance"
)]
fn bury(dx: i32, dy: i32, dz: i32, horizontal: f32) -> f32 {
    let x = dx as f32 * horizontal;
    let y = dy as f32 * 0.5;
    let z = dz as f32 * horizontal;
    let squared = x * x + y * y + z * z;
    if squared >= 36.0 {
        return 0.0;
    }
    1.0 - narrow(f64::from(squared).sqrt()) / 6.0
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Java performs the weight arithmetic in float"
)]
fn beard(dx: i32, dy: i32, dz: i32, height: i32) -> f32 {
    if ![dx, dy, dz].into_iter().all(|d| (-12..12).contains(&d)) {
        return 0.0;
    }
    let x = dx as f32;
    let y = height as f32 + 0.5;
    let z = dz as f32;
    let squared = x * x + y * y + z * z;
    let weight = -y * fast_inverse_sqrt(f64::from(squared / 2.0)) / 2.0;
    let index = ((dz + 12) * 24 + dx + 12) * 24 + dy + 12;
    weight * KERNEL[index.cast_unsigned() as usize]
}

// Vanilla uses a double-precision estimate and one Newton step, then
// rounds the result to float before multiplying by the height.
fn fast_inverse_sqrt(value: f64) -> f32 {
    let bits = 6_910_469_410_427_058_090_u64 - (value.to_bits() >> 1);
    let estimate = f64::from_bits(bits);
    narrow(estimate * (1.5 - 0.5 * value * estimate * estimate))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "26.4 explicitly narrows this value to binary32"
)]
fn narrow(value: f64) -> f32 {
    value as f32
}

// The kernel varies fastest along Y. Its sampled Y has a half-block
// offset, so the two ends of the integer range are -12 and +11.
static KERNEL: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    let mut values = Vec::with_capacity(24 * 24 * 24);
    for z in -12..12 {
        for x in -12..12 {
            for y in -12..12 {
                let height = f64::from(y) + 0.5;
                let squared = f64::from(x * x) + height * height + f64::from(z * z);
                values.push(narrow(std::f64::consts::E.powf(-squared / 16.0)));
            }
        }
    }
    values.into_boxed_slice()
});
