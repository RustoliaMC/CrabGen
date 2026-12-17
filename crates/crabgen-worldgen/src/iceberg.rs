//! Bounded sine and cosine for iceberg angles in [0, 5π/2].
//!
//! One last-bit sine difference between platform math libraries can move
//! an entire column inside an ellipse and change every later draw. Compute
//! these two numbers once per rotation with compensated intermediates.

use std::f64::consts::FRAC_PI_2;

/// Returns `(cosine, sine)` for a Java iceberg or cutout angle in radians.
///
/// The supported interval is zero through 5π/2, inclusive. Inputs outside
/// this range return two NaNs. Retain the pair across all distance tests
/// for one rotation so the placement loop never recomputes it.
#[must_use]
pub fn iceberg_rotation(angle: f64) -> (f64, f64) {
    // Split π/2 into its nearest f64 and the residual. The high part's
    // trailing zero bits allow multiplying by any of these five quadrants
    // without losing a bit.
    const RESIDUAL: f64 = 6.123_233_995_736_766e-17;
    if !(0.0..=5.0 * FRAC_PI_2).contains(&angle) {
        return (f64::NAN, f64::NAN);
    }
    let turns = (0..=5)
        .find(|&q| angle <= (f64::from(q) + 0.5) * FRAC_PI_2)
        .unwrap_or(5);
    let n = f64::from(turns);
    let x = Pair::new(angle - n * FRAC_PI_2, -n * RESIDUAL);
    let square = x.mul(Pair {
        hi: -x.hi,
        lo: -x.lo,
    });
    let mut cos = Pair { hi: 1.0, lo: 0.0 };
    let mut sin = x;
    let mut term = cos;
    // |x| ≤ π/4, so the omitted cosine term is smaller than 1e-28.
    for k in 1..=12 {
        let i = 2 * k;
        term = term.mul(square).div(f64::from(i * (i - 1)));
        cos = cos.add(term);
        sin = sin.add(term.mul(x).div(f64::from(i + 1)));
    }
    match turns % 4 {
        0 => (cos.hi, sin.hi),
        1 => (-sin.hi, cos.hi),
        2 => (-cos.hi, -sin.hi),
        _ => (sin.hi, -cos.hi),
    }
}

#[derive(Clone, Copy)]
struct Pair {
    hi: f64,
    lo: f64,
}

impl Pair {
    fn new(a: f64, b: f64) -> Self {
        let hi = a + b;
        let delta = hi - a;
        let lo = (a - (hi - delta)) + (b - delta);
        Self { hi, lo }
    }

    fn add(self, other: Self) -> Self {
        let sum = Self::new(self.hi, other.hi);
        Self::new(sum.hi, sum.lo + self.lo + other.lo)
    }

    fn mul(self, other: Self) -> Self {
        let product = self.hi * other.hi;
        let error = self.hi.mul_add(other.hi, -product) + self.hi * other.lo + self.lo * other.hi;
        Self::new(product, error)
    }

    fn div(self, denominator: f64) -> Self {
        let quotient = self.hi / denominator;
        let remainder = (-quotient).mul_add(denominator, self.hi) + self.lo;
        Self::new(quotient, remainder / denominator)
    }
}

#[test]
fn stock_pilot_ellipse_boundary() {
    let angle = f64::from_bits(0x3fe2_4f31_8d89_1e1c);
    let (cos, sin) = iceberg_rotation(angle);
    assert_eq!(cos.to_bits(), 0x3fea_e741_96c3_82d9);
    assert_eq!(sin.to_bits(), 0x3fe1_539a_22e1_b732);

    let north = f64::from_bits(0x400f_23c8_195c_4102);
    let (cos, sin) = iceberg_rotation(north);
    assert_eq!(cos.to_bits(), 0xbfe7_6515_de29_5556);
    assert_eq!(sin.to_bits(), 0xbfe5_d540_18f2_d6f4);
}

#[test]
fn only_angles_generated_by_the_feature_are_supported() {
    for angle in [0.0, FRAC_PI_2, 4.0 * FRAC_PI_2, 5.0 * FRAC_PI_2] {
        let (cos, sin) = iceberg_rotation(angle);
        assert!(cos.is_finite() && sin.is_finite());
    }
    for angle in [-1.0, (5.0 * FRAC_PI_2).next_up(), f64::NAN, f64::INFINITY] {
        let (cos, sin) = iceberg_rotation(angle);
        assert!(cos.is_nan() && sin.is_nan());
    }
}
