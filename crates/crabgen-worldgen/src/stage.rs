//! Java Edition generation contracts, independent of scheduling and storage.
//!
//! Order is the vanilla status order. A release may omit a stage. Look up
//! dependencies on its profile before using ordered comparisons.

/// Identifier on the generation pyramid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Holder exists without generated data.
    Empty,
    /// Local structure owners.
    StructureStarts,
    /// Links to intersecting starts.
    StructureReferences,
    /// Unzoomed quart biomes as a separate status in 26.4.
    NoiseBiomes,
    /// Biomes ready for terrain.
    Biomes,
    /// Shaped and carved blocks, before decoration.
    Terrain,
    /// Structure and biome feature writes.
    Features,
    /// Initialize light sources.
    InitializeLight,
    /// Propagated initial light.
    Light,
    /// Initial population.
    Spawn,
    /// Fully generated chunk, prior to host activation.
    Full,
}

impl Stage {
    /// Vanilla status key. Different versions need not support every key.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Empty => "minecraft:empty",
            Self::StructureStarts => "minecraft:structure_starts",
            Self::StructureReferences => "minecraft:structure_references",
            Self::NoiseBiomes => "minecraft:noise_biomes",
            Self::Biomes => "minecraft:biomes",
            Self::Terrain => "minecraft:terrain",
            Self::Features => "minecraft:features",
            Self::InitializeLight => "minecraft:initialize_light",
            Self::Light => "minecraft:light",
            Self::Spawn => "minecraft:spawn",
            Self::Full => "minecraft:full",
        }
    }
}

/// Direct inputs for one generation step. These are single-step requirements,
/// distinct from the fully expanded dependency footprint of a fresh chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Status the host may install if the result and all inputs remain current.
    pub target: Stage,
    /// Minimum input status by Chebyshev distance, starting with the center.
    pub direct: &'static [Stage],
    /// Maximum Chebyshev distance for block writes. A stage may change
    /// metadata, light or residents even if block writes are prohibited.
    pub writes: Option<u8>,
}

impl Step {
    /// Minimum status required from a neighbor with this relative chunk offset.
    #[must_use]
    pub fn required(self, offset: [i32; 2]) -> Option<Stage> {
        let [x, z] = offset.map(i32::unsigned_abs);
        self.direct.get(usize::try_from(x.max(z)).ok()?).copied()
    }

    /// Enumerate relative positions with the center included when required.
    /// The host owns tickets and must coordinate each region independently.
    pub fn inputs(self) -> impl Iterator<Item = ([i32; 2], Stage)> {
        let radius = i32::try_from(self.direct.len()).unwrap_or(i32::MAX) - 1;
        (-radius..=radius).flat_map(move |x| {
            (-radius..=radius).filter_map(move |z| {
                let offset = [x, z];
                Some((offset, self.required(offset)?))
            })
        })
    }
}

/// Immutable identity and generation rules for a compiled provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Exact Java release, without aliases.
    pub release: &'static str,
    /// Save format version of the built-in generation data.
    pub data_version: i32,
    /// Ordered generation steps. The presence of a step describes stock
    /// dependencies and does not imply that a consumer can execute it.
    pub generation: &'static [Step],
}

impl Profile {
    /// Look up a step in this release only.
    #[must_use]
    pub fn step(self, stage: Stage) -> Option<Step> {
        self.generation.iter().copied().find(|s| s.target == stage)
    }

    /// Resolve a namespaced status, rejecting keys absent from this profile.
    #[must_use]
    pub fn status(self, name: &str) -> Option<Stage> {
        self.generation
            .iter()
            .find(|s| s.target.name() == name)
            .map(|s| s.target)
    }

    /// Whether this supported status meets the indicated minimum.
    #[must_use]
    pub fn satisfies(self, current: Stage, required: Stage) -> bool {
        current >= required && self.step(current).is_some() && self.step(required).is_some()
    }
}
