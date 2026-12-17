//! Single-precision cubic splines for Java 26.4 density functions.
//!
//! The tests check the evaluation order of `CubicSpline.Multipoint.sample`
//! against raw JVM float bits, including neighboring floats at the knots.

/// One knot whose value may itself be a nested spline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point<T> {
    /// Coordinate of the knot on the sampled axis.
    pub location: f32,
    /// Constant or nested input evaluated at the current world position.
    pub value: T,
    /// Slope at this knot, in output units per coordinate unit.
    pub derivative: f32,
}

/// Evaluate a validated sequence of knots with finite, strictly increasing locations.
///
/// Returns `None` for an empty spline. Endpoints extend linearly. Interior
/// samples evaluate only the two adjacent values, left first. At an interior
/// knot, the interval begins at that knot. A NaN input evaluates no values.
///
/// ```
/// use crabgen_worldgen::spline::{Point, sample};
/// let points = [Point { location: 1.0, value: 4.0, derivative: 2.0 }];
/// assert_eq!(sample(3.0, &points, |value| *value), Some(8.0));
/// ```
pub fn sample<T>(x: f32, points: &[Point<T>], mut eval: impl FnMut(&T) -> f32) -> Option<f32> {
    let first = points.first()?;
    let last = points.last()?;
    if x.is_nan() {
        return Some(f32::NAN);
    }
    if x <= first.location || x >= last.location {
        let end = if x <= first.location { first } else { last };
        let value = eval(&end.value);
        // Vanilla skips the product for a flat endpoint, preserving signed
        // zero and avoiding 0 * infinity.
        return Some(if end.derivative == 0.0 {
            value
        } else {
            value + end.derivative * (x - end.location)
        });
    }

    let [left, right] = points
        .array_windows()
        .find(|[_, right]| x < right.location)?;
    let start = eval(&left.value);
    let end = eval(&right.value);
    let width = right.location - left.location;
    let delta = end - start;
    let t = (x - left.location) / width;
    let from_left = left.derivative * width - delta;
    let from_right = -right.derivative * width + delta;
    // Keep both lerps in the same binary32 order as Mth.lerp. Expanding
    // the equivalent Hermite polynomial changes rounding near the knots.
    let line = start + t * delta;
    let correction = from_left + t * (from_right - from_left);
    Some(line + t * (1.0 - t) * correction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_java_26_4_float_bits() {
        // CubicSpline.builder(BoundedFloatFunction.IDENTITY) with four
        // addPoint(location, value, derivative) calls on the stock 26.4 JAR.
        let points = [
            (-0.963, 0.87, -1.325),
            (-0.123, -0.435, 0.05),
            (0.37, 1.5, -3.24),
            (0.6, -0.234, 0.0),
        ]
        .map(|(location, value, derivative)| Point {
            location,
            value,
            derivative,
        });
        for (x, expected) in [
            (-2.125, 0x401a_37b4),
            (-0.963, 0x3f5e_b852),
            ((-0.963_f32).next_up(), 0x3f5e_b850),
            (-0.52, 0x3cdf_d360),
            (-0.293, 0xbead_152c),
            ((-0.123_f32).next_down(), 0xbede_b854),
            (-0.123, 0xbede_b852),
            ((-0.123_f32).next_up(), 0xbede_b852),
            (0.0, 0xbd64_0a66),
            (0.13, 0x3f47_4eb4),
            (0.25, 0x3fb7_bff8),
            (0.37, 0x3fc0_0000),
            (0.473, 0x3f2a_9d43),
            (0.533, 0x3d9d_787e),
            (0.6_f32.next_down(), 0xbe6f_9db4),
            (0.6, 0xbe6f_9db2),
            (f32::INFINITY, 0xbe6f_9db2),
            (f32::NAN, 0x7fc0_0000),
        ] {
            let value = sample(x, &points, |value| *value).unwrap();
            assert_eq!(value.to_bits(), expected, "x = {x:?}");
        }
    }

    #[test]
    fn evaluates_only_the_selected_values_in_order() {
        let points = [0.0, 1.0, 2.0].map(|location| Point {
            location,
            value: location.to_bits(),
            derivative: 0.0,
        });
        let mut calls = Vec::new();
        for x in [0.0, 1.0, 2.0, f32::NAN] {
            let _ = sample(x, &points, |&value| {
                calls.push(value);
                0.0
            });
        }
        assert_eq!(calls, [0.0_f32, 1.0, 2.0, 2.0].map(f32::to_bits));
    }

    #[test]
    fn empty_and_single_splines() {
        assert!(sample::<f32>(1.0, &[], |x| *x).is_none());
        let flat = Point {
            location: 0.0,
            value: -0.0,
            derivative: -0.0,
        };
        let result = sample(2.0, &[flat], |x| *x).unwrap();
        assert!(result.is_sign_negative());
        let line = Point {
            derivative: 2.0,
            ..flat
        };
        for x in [-1.5, 0.0, 1.5] {
            let result = sample(x, &[line], |x| *x).unwrap();
            assert_eq!(result.to_bits(), (2.0 * x).to_bits());
        }
    }
}
