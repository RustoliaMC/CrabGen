//! Explicit Java 26.3 structure stages. A host can share start results
//! across overlapping terrain requests without copying piece layouts.

use super::{
    Arc, Beardifier, Binding, ChunkPos, DataPack, Error, QuartChunk, Stage, Terrain, Worker, World,
    WorldId,
};
pub use crabgen_java_26_3::structures::Start;
use crabgen_java_26_3::structures::{Structures, Traversal};
use std::collections::{BTreeMap, BTreeSet};

const SIDE: usize = 17;
const COUNT: usize = SIDE * SIDE;

/// Starts owned by one coordinate. An empty result is still a completed stage.
#[derive(Debug)]
pub struct StartChunk {
    binding: Arc<Binding>,
    position: ChunkPos,
    starts: Vec<Start>,
}

impl StartChunk {
    /// Owning chunk in this world.
    #[must_use]
    pub const fn position(&self) -> ChunkPos {
        self.position
    }

    /// Accepted layouts before block placement.
    #[must_use]
    pub fn starts(&self) -> &[Start] {
        &self.starts
    }
}

/// Links and compiled density contributions for one terrain request.
#[derive(Debug)]
pub struct References {
    binding: Arc<Binding>,
    position: ChunkPos,
    links: BTreeMap<String, Vec<i64>>,
    influences: Beardifier,
}

impl References {
    /// Chunk influenced by these references.
    #[must_use]
    pub const fn position(&self) -> ChunkPos {
        self.position
    }

    /// Packed owner coordinates per structure ID, in saved reference order.
    /// The order of map keys has no bearing on density accumulation.
    #[must_use]
    pub fn entries(&self) -> &BTreeMap<String, Vec<i64>> {
        &self.links
    }

    /// Structure density at an absolute block position in this target.
    /// Only the target column from Y −64 through 319 has complete inputs.
    #[must_use]
    pub fn density(&self, position: [i32; 3]) -> f32 {
        self.influences.sample(position)
    }

    fn validate(&self, world: &World, target: ChunkPos) -> Result<(), Error> {
        check(&self.binding, &world.binding, self.position, target)
    }
}

fn check(
    source: &Arc<Binding>,
    binding: &Arc<Binding>,
    actual: ChunkPos,
    expected: ChunkPos,
) -> Result<(), Error> {
    if !Arc::ptr_eq(source, binding) {
        return Err(Error::Binding(actual));
    }
    if actual != expected {
        return Err(Error::Neighbor { expected, actual });
    }
    Ok(())
}

impl ChunkPos {
    /// All 289 required start owners, northwest to southeast with X fastest.
    ///
    /// # Errors
    /// Rejects a target without room for the complete structure neighborhood.
    pub fn start_window(self) -> Result<[Self; COUNT], Error> {
        self.check(8)?;
        let mut positions = [self; COUNT];
        let offsets = (-8..=8).flat_map(|z| (-8..=8).map(move |x| (x, z)));
        for (slot, (dx, dz)) in positions.iter_mut().zip(offsets) {
            *slot = Self(self.0 + dx, self.1 + dz);
        }
        Ok(positions)
    }
}

impl World {
    /// Bind a normal Java 26.3 Overworld with structure starts and references.
    /// All resources are compiled before worker queries. Structure blocks
    /// and feature placement are later stages.
    ///
    /// # Errors
    /// Rejects other releases, incompatible data and unsupported resources.
    pub fn normal_overworld_with_structures(
        id: WorldId,
        release: &str,
        seed: i64,
        data: &DataPack,
    ) -> Result<Self, Error> {
        if release != "26.3" {
            return Err(Error::Unsupported {
                release: super::profile(release)
                    .ok_or_else(|| Error::Release(release.to_owned()))?
                    .release,
                stage: Stage::StructureStarts,
            });
        }
        Self::bind(id, release, seed, data, true)
    }

    /// Generate one independently cacheable owner result from the seed.
    ///
    /// # Errors
    /// Rejects disabled structures, invalid coordinates or layout failures.
    pub fn structure_starts(&self, position: ChunkPos) -> Result<StartChunk, Error> {
        position.check(0)?;
        let provider = self.structures.as_ref().ok_or(Error::StructuresDisabled)?;
        Ok(StartChunk {
            binding: Arc::clone(&self.binding),
            position,
            starts: provider.in_chunk([position.0, position.1])?,
        })
    }

    /// Link a complete [`ChunkPos::start_window`] using unambiguous traversal.
    ///
    /// # Errors
    /// Rejects missing, misplaced or foreign inputs, disabled structures and
    /// ambiguous ordering across multiple terrain-adjusting structure IDs.
    pub fn structure_references(
        &self,
        position: ChunkPos,
        owners: &[&StartChunk],
    ) -> Result<References, Error> {
        self.link(position, owners, Traversal::Unique)
    }

    /// Link without an observed traversal when every possible manager order
    /// yields bit-identical density throughout the target. For one or no
    /// adjusting families this costs the same as [`Self::structure_references`].
    ///
    /// # Errors
    /// Rejects invalid owners as in [`Self::structure_references`]. A differing
    /// density or more than three adjusting IDs needs an observed order.
    pub fn structure_references_if_invariant(
        &self,
        position: ChunkPos,
        owners: &[&StartChunk],
    ) -> Result<References, Error> {
        self.link(position, owners, Traversal::Invariant)
    }

    /// Discover the unique terrain-adjusting IDs for a target before linking.
    /// The set borrows the starts in the supplied [`ChunkPos::start_window`].
    /// Its sorted order has no generation meaning. Scan the observed manager
    /// traversal in order, consuming each required ID on its first occurrence.
    /// Referenced families with no terrain adjustment are excluded.
    ///
    /// # Errors
    /// Rejects invalid targets, disabled structures, missing or misplaced
    /// owners and owners from a different binding.
    ///
    /// ```no_run
    /// # use crabgen_engine::{ChunkPos, StartChunk, World};
    /// # fn example(world: &World, target: ChunkPos, owners: &[&StartChunk], observed: &[&str])
    /// #     -> Result<(), crabgen_engine::Error> {
    /// let mut required = world.structure_adjustment_ids(target, owners)?;
    /// let order: Vec<_> = observed.iter().copied().filter(|id| required.remove(*id)).collect();
    /// // The link step rejects missing IDs if the observation was incomplete.
    /// let links = world.structure_references_in_order(target, owners, &order)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn structure_adjustment_ids<'a>(
        &self,
        position: ChunkPos,
        owners: &[&'a StartChunk],
    ) -> Result<BTreeSet<&'a str>, Error> {
        self.checked_provider(position, owners)?
            .adjustment_ids(
                [position.0, position.1],
                owners.iter().copied().flat_map(StartChunk::starts),
            )
            .map_err(Error::from)
    }

    /// Link with a supplied traversal of all referenced terrain-affecting IDs.
    /// See [`Self::structure_adjustment_ids`] for the required set.
    /// The engine reconstructs the owner order within each ID.
    ///
    /// # Errors
    /// Rejects the same invalid inputs as [`Self::structure_references`]
    /// and incomplete, duplicate or unrelated IDs in the supplied order.
    pub fn structure_references_in_order(
        &self,
        position: ChunkPos,
        owners: &[&StartChunk],
        order: &[&str],
    ) -> Result<References, Error> {
        self.link(position, owners, Traversal::Observed(order))
    }

    fn checked_provider(
        &self,
        position: ChunkPos,
        owners: &[&StartChunk],
    ) -> Result<&Structures, Error> {
        let positions = position.start_window()?;
        let provider = self.structures.as_ref().ok_or(Error::StructuresDisabled)?;
        if owners.len() != COUNT {
            return Err(Error::StartCount(owners.len()));
        }
        for (expected, owner) in positions.into_iter().zip(owners) {
            check(&owner.binding, &self.binding, owner.position, expected)?;
        }
        Ok(provider)
    }

    fn link(
        &self,
        position: ChunkPos,
        owners: &[&StartChunk],
        order: Traversal<'_>,
    ) -> Result<References, Error> {
        let linked = self.checked_provider(position, owners)?.linked_from(
            [position.0, position.1],
            owners.iter().copied().flat_map(StartChunk::starts),
            order,
        )?;
        Ok(References {
            position,
            binding: Arc::clone(&self.binding),
            links: linked.references,
            influences: linked.inputs.finish(),
        })
    }
}

impl Worker<'_> {
    /// Use a validated structure neighborhood and supplied pristine quart chunks.
    ///
    /// # Errors
    /// Rejects foreign or misplaced references and the failures of [`Self::terrain`].
    pub fn terrain_with_references(
        &mut self,
        position: ChunkPos,
        neighbors: [&QuartChunk; 9],
        references: &References,
    ) -> Result<Terrain, Error> {
        references.validate(self.world, position)?;
        self.terrain_inputs(position, neighbors, Some(&references.influences))
    }

    /// Use a validated structure neighborhood with internally sampled biomes.
    ///
    /// # Errors
    /// Rejects foreign or misplaced references and terrain evaluation failures.
    pub fn fresh_terrain_with_references(
        &mut self,
        position: ChunkPos,
        references: &References,
    ) -> Result<Terrain, Error> {
        references.validate(self.world, position)?;
        self.fresh_inputs(position, Some(&references.influences))
    }
}
