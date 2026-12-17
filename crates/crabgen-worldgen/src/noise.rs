//! Seeded scalar noise used by the 26.4 terrain and climate samplers.
//!
//! Keep coordinates in double precision until the lattice offset or octave
//! weight is narrowed. Dot products, interpolation and layer accumulation
//! are single precision. These boundaries are observable in the Java vectors.

mod blended;
mod normal;
mod perlin;

pub use blended::{BlendedNoise, BlendedParameters};
pub use normal::{NoiseParameters, NormalNoise, Normalization};
pub use perlin::{PerlinNoise, SmearedPerlinNoise};

use crate::random::InvalidBound;
use std::{error::Error, fmt};

/// Failure to initialize a noise sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseError {
    /// The source rejected a valid permutation bound.
    Random(InvalidBound),
    /// A source produced a permutation index outside the requested bound.
    InvalidPermutationIndex(i32),
    /// The base octave must be between -32 and 32, inclusive.
    BaseOctave(i32),
    /// The number of octaves must be between 1 and 32, inclusive.
    OctaveCount(usize),
    /// The base amplitude is outside the range accepted by the vanilla codec.
    BaseAmplitude,
    /// A nonempty list must have one modifier for every octave.
    ModifierCount {
        /// Number of octaves.
        expected: u8,
        /// Number of supplied modifiers.
        actual: usize,
    },
    /// The modifier at this zero-based index is outside the accepted range.
    Modifier(usize),
    /// The legacy Nether algorithm cannot generate positive octaves.
    PositiveLegacyOctave,
    /// The vertical smearing scale must be finite and nonnegative.
    SmearScale,
    /// The named blended noise parameter is outside its vanilla codec range.
    BlendedParameter(&'static str),
}

impl fmt::Display for NoiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Random(bound) => write!(f, "source rejected permutation bound {}", bound.0),
            Self::InvalidPermutationIndex(index) => write!(f, "invalid shuffle offset {index}"),
            Self::BaseOctave(value) => write!(f, "base octave {value} outside -32..=32"),
            Self::OctaveCount(value) => write!(f, "octave count {value} outside 1..=32"),
            Self::BaseAmplitude => f.write_str("invalid base amplitude for normal noise"),
            Self::ModifierCount { expected, actual } => {
                write!(f, "expected {expected} amplitude modifiers, got {actual}")
            }
            Self::Modifier(index) => write!(f, "invalid amplitude modifier at index {index}"),
            Self::PositiveLegacyOctave => {
                f.write_str("legacy Nether noise requires nonpositive octaves")
            }
            Self::SmearScale => {
                f.write_str("vertical smearing scale must be finite and nonnegative")
            }
            Self::BlendedParameter(name) => write!(f, "invalid blended noise parameter {name}"),
        }
    }
}

impl Error for NoiseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Random(source) => Some(source),
            _ => None,
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "26.4 explicitly rounds this value to float"
)]
fn narrow(value: f64) -> f32 {
    value as f32
}
