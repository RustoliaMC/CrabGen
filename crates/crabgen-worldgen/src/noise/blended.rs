//! Terrain density from the three smeared Perlin stacks used by vanilla.

use super::{NoiseError, SmearedPerlinNoise, narrow};
use crate::random::RandomSource;

/// Settings for the 26.4 `old_blended_noise` density function.
#[derive(Debug, Clone, Copy)]
pub struct BlendedParameters {
    /// Horizontal input scale in `0.001..=1000`.
    pub xz_scale: f64,
    /// Vertical input scale in `0.001..=1000`.
    pub y_scale: f64,
    /// Horizontal divisor for the mixing function in `0.001..=1000`.
    pub xz_factor: f64,
    /// Vertical divisor for the mixing function in `0.001..=1000`.
    pub y_factor: f64,
    /// Vertical smear multiplier in `1..=8`.
    pub smear_scale_multiplier: f64,
}

impl BlendedParameters {
    fn validate(self) -> Result<(), NoiseError> {
        for (name, value) in [
            ("xz_scale", self.xz_scale),
            ("y_scale", self.y_scale),
            ("xz_factor", self.xz_factor),
            ("y_factor", self.y_factor),
        ] {
            if !(0.001..=1000.0).contains(&value) {
                return Err(NoiseError::BlendedParameter(name));
            }
        }
        if !(1.0..=8.0).contains(&self.smear_scale_multiplier) {
            return Err(NoiseError::BlendedParameter("smear_scale_multiplier"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Octave {
    sampler: SmearedPerlinNoise,
    frequency: f64,
    amplitude: f32,
}

#[derive(Debug, Clone)]
struct Stack(Vec<Octave>);

impl Stack {
    fn new(
        source: &mut impl RandomSource,
        count: u8,
        smear: f64,
        amplitude: f64,
    ) -> Result<Self, NoiseError> {
        let mut octaves = Vec::with_capacity(usize::from(count));
        let mut amplitude = amplitude / (2.0_f64.powi(i32::from(count)) - 1.0);
        let mut frequency = 1.0;
        for _ in 0..count {
            octaves.push(Octave {
                sampler: SmearedPerlinNoise::new(source, smear * frequency)?,
                frequency,
                amplitude: narrow(amplitude),
            });
            frequency *= 0.5;
            amplitude *= 2.0;
        }
        Ok(Self(octaves))
    }

    fn sample(&self, [x, y, z]: [f64; 3]) -> f32 {
        self.0.iter().fold(0.0, |sum, octave| {
            let f = octave.frequency;
            sum + octave.amplitude * octave.sampler.sample(x * f, y * f, z * f)
        })
    }
}

/// The vanilla blended terrain density function.
///
/// ```
/// use crabgen_worldgen::noise::{BlendedNoise, BlendedParameters};
/// use crabgen_worldgen::random::{PositionalRandom, RandomSource, Xoroshiro};
/// let mut terrain = Xoroshiro::new(12_345).fork_positional().by_name("minecraft:terrain");
/// let profile = BlendedParameters {
///     xz_scale: 0.25, y_scale: 0.125, xz_factor: 80., y_factor: 160., smear_scale_multiplier: 8.,
/// };
/// let noise = BlendedNoise::new(&mut terrain, profile)?;
/// assert_eq!(noise.sample(16_128, -64, 16_128).to_bits(), 0xbe4f_9f06);
/// # Ok::<(), crabgen_worldgen::noise::NoiseError>(())
/// ```
#[derive(Debug, Clone)]
pub struct BlendedNoise {
    first: Stack,
    second: Stack,
    mix: Stack,
    limit_scale: [f64; 2],
    mix_scale: [f64; 2],
}

impl BlendedNoise {
    /// Construct the two limit stacks followed by the mixing stack from
    /// one mutable stream. The caller supplies the version's terrain stream.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] for invalid settings or a failed lattice setup.
    pub fn new(
        source: &mut impl RandomSource,
        profile: BlendedParameters,
    ) -> Result<Self, NoiseError> {
        profile.validate()?;
        let xz = 684.412 * profile.xz_scale;
        let y = 684.412 * profile.y_scale;
        let smear = y * profile.smear_scale_multiplier;
        let first = Stack::new(source, 16, smear, 0.999_984_741_210_937_5)?;
        let second = Stack::new(source, 16, smear, 0.999_984_741_210_937_5)?;
        let mix = Stack::new(source, 8, smear / profile.y_factor, 12.75)?;
        Ok(Self {
            first,
            second,
            mix,
            limit_scale: [xz, y],
            mix_scale: [xz / profile.xz_factor, y / profile.y_factor],
        })
    }

    /// Sample blended density at integer block coordinates.
    #[must_use]
    pub fn sample(&self, x: i32, y: i32, z: i32) -> f32 {
        let scaled = |[horizontal, vertical]: [f64; 2]| {
            [
                f64::from(x) * horizontal,
                f64::from(y) * vertical,
                f64::from(z) * horizontal,
            ]
        };
        let weight = self.mix.sample(scaled(self.mix_scale)) + 0.5;
        let point = scaled(self.limit_scale);
        // Vanilla clamps the mixer and returns the exact endpoint at 0/1.
        // Interpolating at 1 can change the low bit of the second sample.
        if weight <= 0.0 {
            return self.first.sample(point);
        }
        if weight >= 1.0 {
            return self.second.sample(point);
        }
        let left = self.first.sample(point);
        let right = self.second.sample(point);
        left + weight * (right - left)
    }
}
