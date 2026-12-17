//! Java 26.4 normal noise combines two Perlin layers per nonzero octave.

use super::{NoiseError, PerlinNoise, narrow};
use crate::random::{PositionalRandom, RandomSource};

const SECOND_SCALE: f64 = 1.018_126_888_217_522_7;
const PERLIN_DEVIATION: f64 = 0.270_224_783_124_521_1;
const TARGET_DEVIATION: f64 = 1.0 / 3.0;

/// Controls how the game scales the summed octave amplitudes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Normalization {
    /// Use the 26.4 default geometric weighting and deviation estimate.
    #[default]
    Enabled,
    /// Skip the initial normalization of the geometric weights.
    Disabled,
    /// Use legacy scaling based on the distance between active octaves.
    Legacy,
}

/// Parameters from one 26.4 normal noise definition.
///
/// Default values correspond to an unmodified single octave at frequency 1.
/// Constructors validate these fields before drawing any seeds.
#[derive(Debug, Clone, Copy)]
pub struct NoiseParameters<'a> {
    /// Log base two of the first frequency, in `-32..=32`.
    pub base_octave: i32,
    /// Number of octaves including zero weights, in `1..=32`.
    pub octave_count: u8,
    /// Positive scale in the range accepted by vanilla's noise codec.
    pub base_amplitude: f64,
    /// Nonnegative weights, one per octave. Empty means all ones.
    pub amplitude_modifiers: &'a [f64],
    /// Vanilla's `normalize` option.
    pub normalize: Normalization,
}

impl Default for NoiseParameters<'_> {
    fn default() -> Self {
        Self {
            base_octave: 0,
            octave_count: 1,
            base_amplitude: 1.0,
            amplitude_modifiers: &[],
            normalize: Normalization::Enabled,
        }
    }
}

impl NoiseParameters<'_> {
    fn validate(self) -> Result<(), NoiseError> {
        if !(-32..=32).contains(&self.base_octave) {
            return Err(NoiseError::BaseOctave(self.base_octave));
        }
        if !(1..=32).contains(&self.octave_count) {
            return Err(NoiseError::OctaveCount(usize::from(self.octave_count)));
        }
        if !(f64::from(1e-5_f32)..=1_000_000.0).contains(&self.base_amplitude) {
            return Err(NoiseError::BaseAmplitude);
        }
        let modifiers = self.amplitude_modifiers;
        if !modifiers.is_empty() && modifiers.len() != usize::from(self.octave_count) {
            return Err(NoiseError::ModifierCount {
                expected: self.octave_count,
                actual: modifiers.len(),
            });
        }
        if let Some(index) = modifiers
            .iter()
            .position(|v| !(0.0..=1_000_000.0).contains(v))
        {
            return Err(NoiseError::Modifier(index));
        }
        Ok(())
    }

    fn octaves(self) -> Vec<Octave> {
        let mut amplitude = self.base_amplitude;
        if self.normalize != Normalization::Disabled {
            amplitude *= geometric_weight(self.octave_count);
        }
        let mut frequency = 2.0_f64.powi(self.base_octave);
        let mut octaves = Vec::with_capacity(usize::from(self.octave_count));
        for index in 0..self.octave_count {
            let modifier = self
                .amplitude_modifiers
                .get(usize::from(index))
                .copied()
                .unwrap_or(1.0);
            if modifier != 0.0 {
                octaves.push(Octave {
                    number: self.base_octave + i32::from(index),
                    frequency,
                    amplitude: amplitude * modifier,
                });
            }
            amplitude *= 0.5;
            frequency *= 2.0;
        }
        octaves
    }

    fn normalization(self, octaves: &[Octave]) -> f64 {
        let factor = normalization_factor(octaves);
        if self.normalize == Normalization::Legacy && factor != 0.0 {
            parity_factor(self.base_amplitude, octaves)
        } else {
            factor
        }
    }
}

#[derive(Debug)]
struct Octave {
    number: i32,
    frequency: f64,
    amplitude: f64,
}

fn geometric_weight(count: u8) -> f64 {
    let count = i32::from(count);
    2.0_f64.powi(count - 1) / (2.0_f64.powi(count) - 1.0)
}

fn normalization_factor(octaves: &[Octave]) -> f64 {
    let mut sum = 0.0;
    let mut compensation = 0.0;
    let mut variance = 0.0;
    for octave in octaves {
        // Java's DoubleStream.sum performs compensated summation here.
        // Its separate variance loop uses ordinary left-to-right addition.
        let weight = octave.amplitude.abs();
        let adjusted = weight - compensation;
        let next = sum + adjusted;
        compensation = (next - sum) - adjusted;
        sum = next;
        let deviation = PERLIN_DEVIATION * weight;
        variance += deviation * deviation;
    }
    if variance == 0.0 {
        return 0.0;
    }
    let target = (sum - compensation) * TARGET_DEVIATION;
    target / (variance.sqrt() * std::f64::consts::SQRT_2)
}

fn parity_factor(base_amplitude: f64, octaves: &[Octave]) -> f64 {
    let (Some(first), Some(last)) = (octaves.first(), octaves.last()) else {
        return 0.0;
    };
    let span = last.number - first.number + 1;
    let expected = 0.1 * (1.0 + 1.0 / f64::from(span));
    base_amplitude * 0.5 * TARGET_DEVIATION / expected
}

#[derive(Debug, Clone)]
struct Layer {
    noise: PerlinNoise,
    frequency: f64,
    amplitude: f32,
}

/// An immutable stack of weighted 26.4 Perlin noise layers.
///
/// ```
/// use crabgen_worldgen::{noise::{NoiseParameters, NormalNoise}, random::Xoroshiro};
/// let mut random = Xoroshiro::new(12_345);
/// let profile = NoiseParameters { base_octave: -4, octave_count: 3, ..Default::default() };
/// let noise = NormalNoise::new(&mut random, profile)?;
/// assert!(noise.sample(16_384.0, -64.0, 16_384.0).is_finite());
/// # Ok::<(), crabgen_worldgen::noise::NoiseError>(())
/// ```
#[derive(Debug, Clone)]
pub struct NormalNoise {
    layers: Vec<Layer>,
}

impl NormalNoise {
    /// Create the standard paired stack from two independent positional forks.
    /// Zero amplitude octaves retain their positions but allocate no layers.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] for invalid parameters or failed lattice setup.
    pub fn new(
        source: &mut impl RandomSource,
        parameters: NoiseParameters<'_>,
    ) -> Result<Self, NoiseError> {
        parameters.validate()?;
        let octaves = parameters.octaves();
        let factor = parameters.normalization(&octaves);
        let first = source.fork_positional();
        let second = source.fork_positional();
        let mut layers = Vec::with_capacity(octaves.len() * 2);
        // Interleave the two streams per octave. Summing two independent
        // stacks first would round differently at each floating-point add.
        for octave in octaves {
            let name = format!("octave_{}", octave.number);
            let amplitude = narrow(factor * octave.amplitude);
            for (key, scale) in [(&first, 1.0), (&second, SECOND_SCALE)] {
                layers.push(Layer {
                    noise: PerlinNoise::new(&mut key.by_name(&name))?,
                    frequency: octave.frequency * scale,
                    amplitude,
                });
            }
        }
        Ok(Self { layers })
    }

    /// Match `NormalNoise.createParity` for an older amplitude list.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] for an invalid octave, empty or oversized list,
    /// invalid amplitude, or failed lattice setup.
    pub fn parity(
        source: &mut impl RandomSource,
        base_octave: i32,
        modifiers: &[f64],
    ) -> Result<Self, NoiseError> {
        let mut parameters = NoiseParameters {
            base_octave,
            octave_count: u8::try_from(modifiers.len())
                .map_err(|_| NoiseError::OctaveCount(modifiers.len()))?,
            amplitude_modifiers: modifiers,
            ..Default::default()
        };
        parameters.validate()?;
        let octaves = parameters.octaves();
        let factor = normalization_factor(&octaves);
        if factor != 0.0 {
            parameters.base_amplitude = parity_factor(1.0, &octaves) / factor;
        }
        Self::new(source, parameters)
    }

    /// Initialize consecutive stacks with the legacy Nether biome draw order.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] for invalid parameters, any octave above zero,
    /// or failed lattice setup.
    pub fn legacy_nether(
        source: &mut impl RandomSource,
        parameters: NoiseParameters<'_>,
    ) -> Result<Self, NoiseError> {
        parameters.validate()?;
        if parameters.base_octave + i32::from(parameters.octave_count) - 1 > 0 {
            return Err(NoiseError::PositiveLegacyOctave);
        }
        let octaves = parameters.octaves();
        let factor = narrow(parameters.normalization(&octaves) * parameters.base_amplitude);
        let mut layers = Vec::with_capacity(octaves.len() * 2);
        for scale in [1.0, SECOND_SCALE] {
            let start = layers.len();
            // The octave at zero is always constructed, even if discarded.
            // At each lower omitted frequency Java skips exactly 262 draws.
            for number in (parameters.base_octave..=0).rev() {
                let index = number - parameters.base_octave;
                let modifier = parameters
                    .amplitude_modifiers
                    .get(index.cast_unsigned() as usize)
                    .copied()
                    .unwrap_or(1.0);
                let active = index < i32::from(parameters.octave_count) && modifier != 0.0;
                if !active && number != 0 {
                    source.consume(262);
                    continue;
                }
                let noise = PerlinNoise::new(source)?;
                if active {
                    let weight = geometric_weight(parameters.octave_count) * 2.0_f64.powi(-index);
                    layers.push(Layer {
                        noise,
                        frequency: 2.0_f64.powi(number) * scale,
                        amplitude: narrow(weight * modifier) * factor,
                    });
                }
            }
            layers[start..].reverse();
        }
        Ok(Self { layers })
    }

    /// Sum the layers at finite noise-space coordinates in Java order.
    #[must_use]
    pub fn sample(&self, x: f64, y: f64, z: f64) -> f32 {
        self.layers.iter().fold(0.0, |sum, layer| {
            let f = layer.frequency;
            sum + layer.amplitude * layer.noise.sample(x * f, y * f, z * f)
        })
    }

    /// Sample the XZ plane at noise-space Y = 0.
    #[must_use]
    pub fn sample_2d(&self, x: f64, z: f64) -> f32 {
        self.sample(x, 0.0, z)
    }
}
