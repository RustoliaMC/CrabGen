//! Stock radius arithmetic uses single precision, including ceiling the
//! half-width. The signed-distance tests use doubles after the random offset.

use super::{InvalidBound, Random, RandomSource};

use crabgen_worldgen::iceberg::iceberg_rotation;

#[derive(Clone, Copy)]
pub(super) struct Rotation {
    cos: f64,
    sin: f64,
}

impl Rotation {
    pub(super) fn new(angle: f64) -> Self {
        let (cos, sin) = iceberg_rotation(angle);
        Self { cos, sin }
    }

    // Either radius can vanish. As in Java the resulting infinities and
    // NaNs are outside the strict negative-distance test.
    pub(super) fn distance(self, x: i32, z: i32, major: i32, minor: i32) -> f64 {
        let dx = f64::from(x);
        let dz = f64::from(z);
        let u = (dx * self.cos - dz * self.sin) / f64::from(major);
        let v = (dx * self.sin + dz * self.cos) / f64::from(minor);
        u * u + v * v - 1.0
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Local dimensions and squared offsets fit exactly in single precision"
)]
fn local(value: i32) -> f32 {
    value as f32
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Ceiled radii in a bounded 26.4 iceberg fit in i32"
)]
fn ceil(v: f32) -> i32 {
    v.ceil() as i32
}

pub(super) fn circle(x: i32, z: i32, radius: i32, random: &mut Random) -> f64 {
    let irregularity = 10.0 * random.next_float().clamp(0.2, 0.8) / local(radius);
    f64::from(irregularity) + f64::from(x * x) + f64::from(z * z) - f64::from(radius * radius)
}

pub(super) fn round(
    y: i32,
    height: i32,
    width: i32,
    random: &mut Random,
) -> Result<i32, InvalidBound> {
    let scale = 3.5 - random.next_float();
    let denominator = local(height) * scale;
    let t = if height > 15 + random.next_int_bound(5)? {
        let step = if y < 3 + random.next_int_bound(6)? {
            y / 2
        } else {
            y
        };
        local(step) / (denominator * 0.4)
    } else {
        local(y * y) / denominator
    };
    Ok(ceil((1.0 - t) * local(width) / 2.0))
}

pub(super) fn ellipse(y: i32, height: i32, width: i32) -> i32 {
    ceil((1.0 - local(y * y) / local(height)) * local(width) / 2.0)
}

pub(super) fn submerged(y: i32, depth: i32, width: i32) -> i32 {
    ceil(local(width) * (1.0 - local(y * y) / (local(depth) * 8.0)))
}

pub(super) fn steep(depth: i32, total: i32, width: i32, random: &mut Random) -> i32 {
    let scale = 1.0 + random.next_float() / 2.0;
    ceil((1.0 - local(depth) / (local(total) * scale)) * local(width) / 2.0)
}

#[test]
fn stock_pilot_excludes_the_boundary() {
    let rotation = Rotation::new(f64::from_bits(0x3fe2_4f31_8d89_1e1c));
    assert_eq!(rotation.distance(-4, 0, 4, 4).to_bits(), 0);
}
