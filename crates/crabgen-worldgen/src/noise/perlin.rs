//! Improved gradient noise, called Perlin noise by Java Edition 26.4.

use super::{NoiseError, narrow};
use crate::random::RandomSource;

const GRADIENTS: [[f32; 3]; 16] = [
    [1., 1., 0.],
    [-1., 1., 0.],
    [1., -1., 0.],
    [-1., -1., 0.],
    [1., 0., 1.],
    [-1., 0., 1.],
    [1., 0., -1.],
    [-1., 0., -1.],
    [0., 1., 1.],
    [0., -1., 1.],
    [0., 1., -1.],
    [0., -1., -1.],
    [1., 1., 0.],
    [0., -1., 1.],
    [-1., 1., 0.],
    [0., -1., -1.],
];

/// A single immutable gradient lattice.
///
/// ```
/// use crabgen_worldgen::{noise::PerlinNoise, random::Xoroshiro};
/// let noise = PerlinNoise::new(&mut Xoroshiro::new(12_345))?;
/// assert_eq!(noise.sample(0.0, 0.0, 0.0).to_bits(), (-0.274_231_6_f32).to_bits());
/// # Ok::<(), crabgen_worldgen::noise::NoiseError>(())
/// ```
#[derive(Clone, Debug)]
pub struct PerlinNoise {
    offsets: [f64; 3],
    permutation: [u8; 256],
}

impl PerlinNoise {
    /// Draw three offsets and shuffle the 256-entry permutation in Java order.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] if a source violates the bounded draw contract.
    pub fn new(source: &mut impl RandomSource) -> Result<Self, NoiseError> {
        let offsets = std::array::from_fn(|_| source.next_double() * 256.0);
        let mut permutation = [0; 256];
        for index in 0..=u8::MAX {
            permutation[usize::from(index)] = index;
        }
        for index in 0..=u8::MAX {
            // Even the last bound of 1 advances the random stream.
            let bound = 256 - i32::from(index);
            let draw = source.next_int_bound(bound).map_err(NoiseError::Random)?;
            let other = u8::try_from(draw)
                .ok()
                .and_then(|offset| index.checked_add(offset))
                .ok_or(NoiseError::InvalidPermutationIndex(draw))?;
            permutation.swap(usize::from(index), usize::from(other));
        }
        Ok(Self {
            offsets,
            permutation,
        })
    }

    /// Sample finite noise-space coordinates using the vanilla wrap period.
    #[must_use]
    pub fn sample(&self, x: f64, y: f64, z: f64) -> f32 {
        self.evaluate(x, y, z, 0.0)
    }

    /// Sample an XZ plane at noise-space Y = 0.
    #[must_use]
    pub fn sample_2d(&self, x: f64, z: f64) -> f32 {
        self.sample(x, 0.0, z)
    }

    fn evaluate(&self, x: f64, y: f64, z: f64, smear: f64) -> f32 {
        let (cell_x, dx) = lattice(x, self.offsets[0]);
        let (cell_y, dy) = lattice(y, self.offsets[1]);
        let (cell_z, dz) = lattice(z, self.offsets[2]);
        let dx = narrow(dx);
        let dz = narrow(dz);
        let fade_x = smoothstep(dx);
        let fade_y = smoothstep(narrow(dy));
        let fade_z = smoothstep(dz);

        // Vertical smearing changes only the distance used for the dots.
        // The interpolation parameter always uses the original fraction.
        let dy = narrow(dy - smear_shift(y, dy, smear));
        let permute = |index| self.permutation[usize::from(index)];
        let x0 = permute(cell_x).wrapping_add(cell_y);
        let x1 = permute(cell_x.wrapping_add(1)).wrapping_add(cell_y);
        let corners = [x0, x1, x0.wrapping_add(1), x1.wrapping_add(1)]
            .map(|i| permute(i).wrapping_add(cell_z));
        let plane = |depth, distance| {
            let [left_low, right_low, left_high, right_high] =
                corners.map(|i| permute(i.wrapping_add(depth)));
            let bottom = lerp(
                fade_x,
                dot(left_low, dx, dy, distance),
                dot(right_low, dx - 1., dy, distance),
            );
            let top = lerp(
                fade_x,
                dot(left_high, dx, dy - 1., distance),
                dot(right_high, dx - 1., dy - 1., distance),
            );
            lerp(fade_y, bottom, top)
        };
        lerp(fade_z, plane(0, dz), plane(1, dz - 1.))
    }
}

/// A Perlin lattice with vertical quantization for blended terrain.
#[derive(Debug, Clone)]
pub struct SmearedPerlinNoise {
    lattice: PerlinNoise,
    smear: f64,
}

impl SmearedPerlinNoise {
    /// Initialize a lattice with a finite nonnegative vertical step size.
    /// Zero disables smearing.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] on an invalid scale or failed lattice shuffle.
    pub fn new(source: &mut impl RandomSource, smear: f64) -> Result<Self, NoiseError> {
        if !smear.is_finite() || smear < 0.0 {
            return Err(NoiseError::SmearScale);
        }
        Ok(Self {
            lattice: PerlinNoise::new(source)?,
            smear,
        })
    }

    /// Sample finite noise-space coordinates with vertical smearing.
    #[must_use]
    pub fn sample(&self, x: f64, y: f64, z: f64) -> f32 {
        self.lattice.evaluate(x, y, z, self.smear)
    }
}

fn smear_shift(y: f64, fraction: f64, scale: f64) -> f64 {
    if scale == 0.0 {
        return 0.0;
    }
    let limit = if y >= 0.0 && y < fraction {
        y
    } else {
        fraction
    };
    // The epsilon is a float widened to double. Preserve the Java int limit
    // when the scale is small enough to make the quotient exceed i32::MAX.
    let steps = (limit / scale + f64::from(1e-7_f32)).floor();
    steps.min(f64::from(i32::MAX)) * scale
}

fn wrap(value: f64) -> f64 {
    const PERIOD: f64 = 33_554_432.0;
    const EDGE: f64 = (PERIOD / 2.0).next_down();
    if (-EDGE..EDGE).contains(&value) {
        value
    } else {
        value - (value / PERIOD + 0.5).floor() * PERIOD
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "wrapped lattice floor is a Java int"
)]
fn lattice(value: f64, offset: f64) -> (u8, f64) {
    let point = wrap(value) + offset;
    let cell = point.floor() as i32;
    (cell.to_le_bytes()[0], point - f64::from(cell))
}

fn smoothstep(t: f32) -> f32 {
    t * t * t * (t * (t * 6. - 15.) + 10.)
}

fn lerp(t: f32, start: f32, end: f32) -> f32 {
    start + t * (end - start)
}

fn dot(index: u8, x: f32, y: f32, z: f32) -> f32 {
    let [gx, gy, gz] = GRADIENTS[usize::from(index & 15)];
    gx * x + gy * y + gz * z
}
