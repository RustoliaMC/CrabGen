//! Seeded inputs and worker-local terrain evaluation. No world or ticket I/O.

#[cfg(feature = "java-26-3")]
pub(super) mod structures;

use super::{DataPack, Error, Profile, Stage, profile};
use crabgen_data::blocks::BlockRegistry;
use crabgen_worldgen::{
    beardifier::Beardifier,
    biome::BiomeZoom,
    biomes::{BiomeId, BiomeSampler, Biomes},
    heightmaps::{Heightmaps, Rules, VOLUME},
    terrain,
};
use std::sync::Arc;

/// World identity supplied by the host. It is independent of seed and name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldId(pub u128);

/// Absolute X and Z in chunks. One chunk is 16 blocks on each horizontal axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkPos(pub i32, pub i32);

impl ChunkPos {
    fn check(self, radius: i32) -> Result<(), Error> {
        let limit = -1_875_000 + radius..1_875_000 - radius;
        if limit.contains(&self.0) && limit.contains(&self.1) {
            Ok(())
        } else {
            Err(Error::Bounds(self))
        }
    }

    fn at(self, index: i32) -> Self {
        Self(self.0 + index % 3 - 1, self.1 + index / 3 - 1)
    }

    /// Northwest to southeast with X changing fastest, center at index four.
    ///
    /// # Errors
    /// Rejects an origin without room for the requested terrain and neighbors.
    pub fn biome_window(self) -> Result<[Self; 9], Error> {
        self.check(9)?;
        Ok([0, 1, 2, 3, 4, 5, 6, 7, 8].map(|i| self.at(i)))
    }
}

/// Identity of an immutable normal Overworld binding.
#[derive(Debug, PartialEq, Eq)]
pub struct Binding {
    /// Host-provided world identity.
    pub id: WorldId,
    /// Exact generation release and status graph.
    pub profile: Profile,
    /// Signed world seed.
    pub seed: i64,
    /// Starts and references are mandatory for terrain when enabled.
    pub generate_structures: bool,
    /// Content hash of the version data and reports.
    pub fingerprint: String,
}

/// Initialization happens once. The host can share this object across workers.
#[derive(Debug)]
pub struct World {
    binding: Arc<Binding>,
    source: terrain::Terrain,
    #[cfg(feature = "java-26-3")]
    structures: Option<crabgen_java_26_3::structures::Structures>,
    heights: Rules,
    zoom: BiomeZoom,
}

/// Raw 4×4×4 biome cells per section, from section −4 through 19.
/// Cells in a section use X fastest, then Z and Y. Only the world that
/// issued this volume may use its local IDs to produce terrain.
#[derive(Debug, Clone)]
pub struct QuartChunk {
    binding: Arc<Binding>,
    position: ChunkPos,
    sections: Vec<[BiomeId; 64]>,
}

impl QuartChunk {
    /// Coordinates of this immutable volume.
    #[must_use]
    pub const fn position(&self) -> ChunkPos {
        self.position
    }

    /// World and input identity.
    #[must_use]
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    /// Retained, unzoomed biomes in bottom-to-top section order.
    #[must_use]
    pub fn sections(&self) -> &[[BiomeId; 64]] {
        &self.sections
    }

    fn sample(&self, [x, y, z]: [i32; 3]) -> BiomeId {
        let y = (y.clamp(-16, 79) + 16).cast_unsigned() as usize;
        let slot =
            (y % 4) * 16 + (z & 3).cast_unsigned() as usize * 4 + (x & 3).cast_unsigned() as usize;
        self.sections[y / 4][slot]
    }
}

/// Completed pre-decoration result. The caller owns it and decides whether
/// its holder and neighbors are still current before applying the changes.
#[derive(Debug)]
pub struct Terrain {
    /// Blocks, zoomed biome IDs and update flags. Strides are X=1, Z=16,
    /// Y=256 with Y starting at −64. No neighbor blocks have changed.
    pub chunk: terrain::Chunk,
    /// Biome palette input retained in the target chunk for Java 26.3.
    pub quarts: QuartChunk,
    /// Four live maps. The surface and floor maps also represent the two
    /// world-generation snapshots before decoration.
    pub heights: Heightmaps,
    /// Section-local postprocessing requests in vanilla order, including
    /// repeats. Pack X, Y and Z into low, middle and high nibbles.
    pub updates: [Vec<u16>; 24],
}

/// Private scratch for a single caller. Drive it from an existing host worker.
#[derive(Debug)]
pub struct Worker<'a> {
    world: &'a World,
    quarts: BiomeSampler<'a>,
    terrain: terrain::Worker<'a>,
}

impl World {
    /// Bind a fresh normal Overworld with structures disabled. No upgrade,
    /// blending, custom generator or live world access is implicit.
    ///
    /// # Errors
    /// Rejects disabled or unknown releases, mismatched caches, missing
    /// registry reports and unsupported generation data before use.
    pub fn normal_overworld(
        id: WorldId,
        release: &str,
        seed: i64,
        data: &DataPack,
    ) -> Result<Self, Error> {
        Self::bind(id, release, seed, data, false)
    }

    fn bind(
        id: WorldId,
        release: &str,
        seed: i64,
        data: &DataPack,
        generate_structures: bool,
    ) -> Result<Self, Error> {
        let profile = profile(release).ok_or_else(|| Error::Release(release.to_owned()))?;
        if data.version() != profile.release || data.data_version() != profile.data_version {
            return Err(Error::Version {
                expected: profile.release,
                actual: data.version(),
            });
        }
        if !data.has_reports() {
            return Err(Error::Reports);
        }
        let (source, zoom) = initialize(profile, seed, data)?;
        #[cfg(feature = "java-26-3")]
        let structures = generate_structures
            .then(|| crabgen_java_26_3::structures::Structures::new(data, &source))
            .transpose()?;
        Ok(Self {
            binding: Arc::new(Binding {
                id,
                seed,
                profile,
                generate_structures,
                fingerprint: data.fingerprint().to_owned(),
            }),
            heights: Rules::load(data, source.blocks())?,
            #[cfg(feature = "java-26-3")]
            structures,
            source,
            zoom,
        })
    }

    /// Immutable settings for this instance.
    #[must_use]
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    /// Registry for mapping full names and state properties to host IDs.
    #[must_use]
    pub fn blocks(&self) -> &BlockRegistry {
        self.source.blocks()
    }

    /// Table for translating biome IDs by namespaced key.
    #[must_use]
    pub fn biomes(&self) -> &Biomes {
        self.source.biomes()
    }

    /// Status attached to a successful quart generation result.
    #[must_use]
    pub fn quart_stage(&self) -> Stage {
        if self.binding.profile.step(Stage::NoiseBiomes).is_some() {
            Stage::NoiseBiomes
        } else {
            Stage::Biomes
        }
    }

    /// Prepare reusable sampling buffers. There is no background executor.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            world: self,
            quarts: self.source.biomes().sampler(),
            terrain: self.source.worker(),
        }
    }
}

fn initialize(
    profile: Profile,
    seed: i64,
    data: &DataPack,
) -> Result<(terrain::Terrain, BiomeZoom), Error> {
    match (profile.release, seed, data) {
        #[cfg(feature = "java-26-3")]
        ("26.3", seed, data) => Ok((
            crabgen_java_26_3::overworld(data, seed)?,
            BiomeZoom::java_26_3(seed),
        )),
        #[cfg(feature = "java-26-4")]
        ("26.4", seed, data) => Ok((
            crabgen_java_26_4::terrain::Terrain::overworld(data, seed)?.into_terrain(),
            BiomeZoom::new(seed),
        )),
        _ => Err(Error::Release(profile.release.to_owned())),
    }
}

impl Worker<'_> {
    /// Generate one quart volume in a fresh region. With structures disabled,
    /// the preceding start and reference sets are empty by construction.
    ///
    /// # Errors
    /// Rejects out-of-range positions and biome sampling failures.
    pub fn biomes(&mut self, position: ChunkPos) -> Result<QuartChunk, Error> {
        position.check(8)?;
        let sections = (-4..20)
            .map(|y| self.quarts.noise_section([position.0, y, position.1]))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(QuartChunk {
            position,
            sections,
            binding: Arc::clone(&self.world.binding),
        })
    }

    /// Run a 26.3 terrain stage on the caller's immutable 3×3 inputs.
    /// The caller retains the inputs and controls scheduling, cancellation
    /// and installation. Read order is specified by [`ChunkPos::biome_window`].
    ///
    /// # Errors
    /// Rejects a different release, misplaced or foreign neighbors, invalid
    /// coordinates and computation failures without modifying the inputs.
    pub fn terrain(
        &mut self,
        position: ChunkPos,
        neighbors: [&QuartChunk; 9],
    ) -> Result<Terrain, Error> {
        self.terrain_inputs(position, neighbors, None)
    }

    fn terrain_inputs(
        &mut self,
        position: ChunkPos,
        neighbors: [&QuartChunk; 9],
        influences: Option<&Beardifier>,
    ) -> Result<Terrain, Error> {
        self.require_terrain(position, influences)?;
        for (expected, volume) in position.biome_window()?.into_iter().zip(neighbors) {
            if !Arc::ptr_eq(&volume.binding, &self.world.binding) {
                return Err(Error::Binding(volume.position));
            }
            if expected != volume.position {
                return Err(Error::Neighbor {
                    expected,
                    actual: volume.position,
                });
            }
        }
        let mut biomes = Vec::with_capacity(VOLUME);
        for y in -4..20 {
            let section = self
                .world
                .zoom
                .section([position.0, y, position.1], |at @ [x, _, z]| {
                    // A quart lookup may cross at most one chunk edge per axis.
                    let col = (x >> 2) - position.0 + 1;
                    let row = (z >> 2) - position.1 + 1;
                    neighbors[(row * 3 + col).cast_unsigned() as usize].sample(at)
                });
            biomes.extend(section);
        }
        let (chunk, updates) =
            self.terrain
                .from_biomes([position.0, position.1], biomes, influences)?;
        Ok(Terrain {
            heights: self.world.heights.compute(&chunk.blocks)?,
            chunk,
            quarts: neighbors[4].clone(),
            updates,
        })
    }

    /// Evaluate one isolated 26.3 request including all its fresh, read-only
    /// biome dependencies. Only valid when there are no saved or edited inputs.
    ///
    /// # Errors
    /// Rejects unsupported releases, invalid coordinates or generation errors.
    pub fn fresh_terrain(&mut self, position: ChunkPos) -> Result<Terrain, Error> {
        self.fresh_inputs(position, None)
    }

    fn fresh_inputs(
        &mut self,
        position: ChunkPos,
        influences: Option<&Beardifier>,
    ) -> Result<Terrain, Error> {
        self.require_terrain(position, influences)?;
        position.check(9)?;
        let quarts = self.biomes(position)?;
        let (chunk, updates) = self
            .terrain
            .with_updates([position.0, position.1], influences)?;
        Ok(Terrain {
            heights: self.world.heights.compute(&chunk.blocks)?,
            chunk,
            quarts,
            updates,
        })
    }

    fn require_terrain(
        &self,
        position: ChunkPos,
        influences: Option<&Beardifier>,
    ) -> Result<(), Error> {
        if self.world.binding.generate_structures && influences.is_none() {
            return Err(Error::MissingReferences(position));
        }
        let release = self.world.binding.profile.release;
        if release != "26.3" {
            return Err(Error::Unsupported {
                release,
                stage: Stage::Terrain,
            });
        }
        Ok(())
    }
}
