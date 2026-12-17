//! Java Edition density functions for fresh terrain with optional structure inputs.
//!
//! Compile once per seed and share the immutable [`Router`] across workers.
//! Each worker owns a [`Sampler`] with independent caches.

mod compile;
mod sample;
#[cfg(test)]
mod tests;

use crate::{
    noise::{BlendedNoise, NoiseError, NormalNoise},
    random::XoroshiroFactory,
    spline::Point,
    upscale::Grid,
};
use crabgen_data::DataPack;
use std::collections::BTreeMap;

pub use sample::{Field, Sampler};

/// Inputs to the normal Overworld's local fluid picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AquiferField {
    /// Resistance between dissimilar neighboring fluid levels.
    Barrier,
    /// Terrain where local fluid pockets are excluded.
    Exclusion,
    /// Degree of saturation.
    Floodedness,
    /// Displacement of the fluid level.
    Spread,
    /// Local lava choice.
    Lava,
    /// Preliminary surface before full terrain sampling.
    Surface,
}

/// Failures during graph construction, before processing any chunks.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Pinned resource not available in this snapshot.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Noise parameters do not match the codec.
    #[error(transparent)]
    Noise(#[from] NoiseError),
    /// Missing parameter or wrong format.
    #[error("Invalid density parameter {0}")]
    Field(&'static str),
    /// Cannot compile this operator yet.
    #[error("Unsupported density operator {0}")]
    Unsupported(String),
    /// A named density refers to itself through its dependencies.
    #[error("Cyclic density function reference {0}")]
    Cycle(String),
}

/// Stock presets that use Overworld noise and the shared climate table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoisePreset {
    /// Standard terrain.
    #[default]
    Normal,
    /// Reduced horizontal climate frequencies.
    LargeBiomes,
    /// Exaggerated landforms.
    Amplified,
}

impl NoisePreset {
    /// Registry key used for both generation and the saved noise generator.
    #[must_use]
    pub const fn settings(self) -> &'static str {
        match self {
            Self::Normal => "minecraft:overworld",
            Self::LargeBiomes => "minecraft:large_biomes",
            Self::Amplified => "minecraft:amplified",
        }
    }
    /// Resolve a known noise generator key. Flat and custom settings are separate.
    #[must_use]
    pub fn from_settings(key: &str) -> Option<Self> {
        [Self::Normal, Self::LargeBiomes, Self::Amplified]
            .into_iter()
            .find(|profile| profile.settings() == key)
    }
}

/// Compiled, seeded Overworld expression graph.
#[derive(Debug)]
pub struct Router {
    preset: NoisePreset,
    key: XoroshiroFactory,
    nodes: Vec<Node>,
    names: BTreeMap<String, Id>,
    climate: [Id; 6],
    aquifer: [Id; 6],
    final_density: Id,
    surface: Id,
}

impl Router {
    pub(crate) fn resolve(&self, id: &str) -> Option<Id> {
        self.names.get(id).copied()
    }

    /// Prepare the normal Overworld for a signed world seed.
    ///
    /// # Errors
    ///
    /// Fails if the snapshot lacks required definitions or the graph contains
    /// unsupported operators, cycles or invalid parameters.
    pub fn overworld(data: &DataPack, seed: i64) -> Result<Self, Error> {
        Self::with_preset(data, seed, NoisePreset::Normal)
    }

    /// Compile the selected Overworld noise router with seed-specific inputs.
    ///
    /// # Errors
    ///
    /// Rejects missing or unsupported settings and density functions.
    pub fn with_preset(data: &DataPack, seed: i64, preset: NoisePreset) -> Result<Self, Error> {
        compile::overworld(data, seed, preset)
    }

    /// The settings used by the terrain, aquifers, surface and spawn search.
    #[must_use]
    pub const fn preset(&self) -> NoisePreset {
        self.preset
    }

    /// Prepare another named noise from this world's seed, for example surface
    /// depth. Call this during setup and reuse the resulting sampler.
    ///
    /// # Errors
    ///
    /// Returns an error for a missing or invalid noise definition.
    pub fn noise(&self, data: &DataPack, id: &str) -> Result<NormalNoise, Error> {
        compile::normal(data, self.key, id)
    }

    /// Allocate private memoization state for scalar block lookups.
    #[must_use]
    pub fn sampler(&self) -> Sampler<'_> {
        Sampler::new(self, sample::Mode::Scalar)
    }

    /// Sample as part of a complete chunk volume. Vanilla changes rounding
    /// order on the innermost interpolation axis when filling a volume.
    #[must_use]
    pub fn volume_sampler(&self) -> Sampler<'_> {
        Sampler::new(self, sample::Mode::Volume)
    }

    /// Prepare one target chunk with its selected structure inputs.
    /// Each influence set receives new caches to prevent cross-chunk reuse
    /// of values dependent on another chunk's pieces.
    #[must_use]
    pub fn volume_with_structures<'a>(
        &'a self,
        influences: &'a crate::beardifier::Beardifier,
    ) -> Sampler<'a> {
        self.volume_sampler().with_structures(influences)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Id(usize);

#[derive(Debug)]
enum Unary {
    Abs,
    Negate,
    Square,
    Cube,
    HalfNegative,
    QuarterNegative,
    Squeeze,
}

#[derive(Debug)]
enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

#[derive(Debug)]
enum Node {
    Beardifier,
    Constant(f32),
    Unary(Unary, Id),
    Binary(Binary, Id, Id),
    Clamp {
        input: Id,
        min: f32,
        max: f32,
    },
    Gradient {
        from: i32,
        to: i32,
        base: f32,
        slope: f32,
    },
    Lerp {
        alpha: Id,
        first: Id,
        second: Id,
    },
    Range {
        input: Id,
        min: f32,
        max: f32,
        inside: Id,
        outside: Id,
    },
    Interval {
        input: Id,
        thresholds: Vec<f32>,
        choices: Vec<Id>,
    },
    Spline {
        coordinate: Id,
        points: Vec<Point<Id>>,
    },
    Noise {
        sampler: NormalNoise,
        scale: [f64; 3],
        shift: [Option<Id>; 3],
    },
    ShiftA(NormalNoise),
    ShiftB(NormalNoise),
    Blended(Box<BlendedNoise>),
    Upscale(Grid, Id),
    Interpolated(Grid, Id),
    Surface {
        density: Id,
        upper: Id,
        lower: i32,
        step: i32,
    },
}
