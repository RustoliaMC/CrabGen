//! In-memory Java generation driven by a caller's own scheduler.
//!
//! The first executable terrain profile is a fresh 26.3 normal Overworld
//! with structures disabled. Load a verified cache once outside the tick
//! loop and share the immutable [`World`]. Each host worker owns its scratch.
//!
//! ```no_run
//! use crabgen_engine::{ChunkPos, DataPack, QuartChunk, Stage, World, WorldId};
//!
//! let data = DataPack::open_for("test/runs/data-dev/26.3", "26.3")?;
//! let world = World::normal_overworld(WorldId(1), "26.3", 12345, &data)?;
//! let step = world.binding().profile.step(Stage::Terrain).ok_or("no terrain")?;
//! assert_eq!(step.required([1, 0]), Some(Stage::Biomes));
//! let mut worker = world.worker();
//! let at = ChunkPos(1024, 1024);
//! let mut volumes = Vec::new();
//! for position in at.biome_window()? {
//!     volumes.push(worker.biomes(position)?);
//! }
//! let inputs: [QuartChunk; 9] = volumes.try_into().map_err(|_| "missing volume")?;
//! let output = worker.terrain(at, inputs.each_ref())?;
//! assert_eq!(output.chunk.blocks.len(), 16 * 384 * 16);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Worker::fresh_terrain`] evaluates the dependencies internally when
//! a request has no saved inputs. Neither method decorates, activates or
//! persists its output. Check the holder and input revisions before installing.
//!
//! For a host feature filter, retain the resolver for the matching release.
//! The two releases can select different quarts at a near tie.
//!
//! ```
//! use crabgen_engine::BiomeZoom;
//!
//! let at = [172_568, 52, 292];
//! assert_eq!(BiomeZoom::java_26_3(0).source(at), [43_141, 13, 73]);
//! assert_eq!(BiomeZoom::new(0).source(at), [43_142, 12, 73]);
//! ```

/// Java 26.3 postprocessing for fresh Overworld inputs, before host tick execution.
#[cfg(feature = "java-26-3")]
pub use crabgen_java_26_3::activation as activation_263;
pub use crabgen_worldgen::stage::{Profile, Stage, Step};

/// The available generation profiles. Support for inspection of a step
/// does not imply support for its execution.
pub const PROFILES: &[Profile] = &[
    #[cfg(feature = "java-26-3")]
    crabgen_java_26_3::PROFILE,
    #[cfg(feature = "java-26-4")]
    crabgen_java_26_4::PROFILE,
];

/// Look up a compiled release by its exact version string.
#[must_use]
pub fn profile(version: &str) -> Option<Profile> {
    PROFILES
        .iter()
        .find(|profile| profile.release == version)
        .copied()
}

#[cfg(feature = "java-26-3")]
pub mod feature_263;

mod capabilities;
mod failure;
mod world;

/// Planning changes to unpublished snapshots. Coverage is partial on Java 26.3.
#[cfg(feature = "java-26-3")]
pub mod activation;

pub use capabilities::{
    CONTRACT_VERSION, Capabilities, Dimension, Operation, Preset, StructureMode, Support,
    TerrainInputs,
};
pub use failure::{ErrorClass, Retry};

#[cfg(feature = "java-26-3")]
pub use world::structures::{References, Start, StartChunk};

pub use crabgen_data::{
    DataPack, Error as DataError,
    blocks::{BlockRegistry, StateId},
};
pub use crabgen_worldgen::{
    biome::BiomeZoom,
    biomes::{BiomeId, Biomes},
    heightmaps::{Heightmaps, Kind},
    iceberg::iceberg_rotation,
};
pub use world::{Binding, ChunkPos, QuartChunk, Terrain, Worker, World, WorldId};

/// Open a verified local cache for a compiled release before binding a world.
///
/// Performs file I/O only during initialization. The cache must include
/// registry and climate reports. Use [`DataPack::open_for`] to inspect
/// a cache that has no reports.
///
/// # Errors
/// Rejects unsupported releases, inaccessible or invalid caches and missing
/// reports. The original [`DataError`] is retained on load failures.
pub fn open_data(path: impl AsRef<std::path::Path>, release: &str) -> Result<DataPack, Error> {
    let profile = profile(release).ok_or_else(|| Error::Release(release.to_owned()))?;
    let data = DataPack::open_for(path, profile.release)?;
    if !data.has_reports() {
        return Err(Error::Reports);
    }
    Ok(data)
}

/// Stage admission or evaluation failed. No result may be installed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Unknown release or compiled without that provider.
    #[error("No compiled provider for Java {0}")]
    Release(String),
    /// Cache verification or an initialization read failed.
    #[error("Cannot load generation data: {0}")]
    Data(#[from] DataError),
    /// The cache belongs to the wrong provider.
    #[error("Expected cache for Java {expected}, got {actual}")]
    Version {
        /// Requested release.
        expected: &'static str,
        /// Verified cache release.
        actual: &'static str,
    },
    /// Block and climate registries are required.
    #[error("The generation cache needs registry and climate reports")]
    Reports,
    /// Stock describes this status, but the engine does not yet implement it.
    #[error("Cannot run {stage:?} on Java {release} through this API")]
    Unsupported {
        /// Bound release.
        release: &'static str,
        /// Requested step.
        stage: Stage,
    },
    /// An operation cannot provide complete coverage for this binding.
    #[error("Cannot run {operation:?} on Java {release} with support {support:?}")]
    Unavailable {
        /// Exact release.
        release: &'static str,
        /// Requested operation.
        operation: Operation,
        /// Availability under current settings.
        support: Support,
    },
    /// Activation rejected the entire private result.
    #[cfg(feature = "java-26-3")]
    #[error("activation failed: {0}")]
    Activation(#[from] activation_263::Error),
    /// Target would exceed the supported generation envelope.
    #[error("No room for the required neighbors at {0:?}")]
    Bounds(ChunkPos),
    /// Structure starts or references could not be computed.
    #[cfg(feature = "java-26-3")]
    #[error(transparent)]
    Structures(#[from] crabgen_java_26_3::structures::Error),
    /// Structure calls require a structure-enabled binding.
    #[cfg(feature = "java-26-3")]
    #[error("Structure generation is disabled")]
    StructuresDisabled,
    /// One start result per position in the 17 by 17 neighborhood is required.
    #[cfg(feature = "java-26-3")]
    #[error("Expected 289 start chunks, got {0}")]
    StartCount(usize),
    /// A structure-enabled binding cannot run terrain without validated references.
    #[error("Missing structure references for {0:?}")]
    MissingReferences(ChunkPos),
    /// A supplied volume was issued under a different binding.
    #[error("Input at {0:?} belongs to another world binding")]
    Binding(ChunkPos),
    /// Inputs must arrive in northwest to southeast order.
    #[error("Expected neighbor {expected:?}, got {actual:?}")]
    Neighbor {
        /// Expected position.
        expected: ChunkPos,
        /// Received position.
        actual: ChunkPos,
    },
    /// Invalid inputs or generation failed.
    #[error(transparent)]
    Terrain(#[from] crabgen_worldgen::terrain::Error),
    /// Climate resolver failed.
    #[error(transparent)]
    Biomes(#[from] crabgen_worldgen::biomes::Error),
    /// Heightmap input was invalid.
    #[error(transparent)]
    Heights(#[from] crabgen_worldgen::heightmaps::Error),
}
