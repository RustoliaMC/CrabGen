//! Reference-order placement in the Nether neighborhood callback.

use super::{Compound, Effect, Error, FortressBlocks, Generated, Progress, Tag};
use crate::{nether_features::Window, pieces, rooms, template_entities};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

const ID: &str = "minecraft:fortress";

impl FortressBlocks {
    /// Place every linked fortress in the current structure slot. Call from
    /// [`crate::nether_features::Features::decorate_rows_with`] only for
    /// `minecraft:fortress`. Pass all starts within the eight-chunk halo.
    /// Returns whether any fortress intersected the current target.
    ///
    /// # Errors
    ///
    /// Propagates invalid piece geometry and rejected world writes. Discard
    /// the affected working set on error.
    pub fn place_linked(
        &self,
        world: &mut Window<'_>,
        starts: &[Generated],
        progress: &mut Progress,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<bool, Error> {
        let target = world.center();
        let linked = pieces::linked(target, starts, ID);
        for &start in &linked {
            self.place_with(world, target, start, progress, random, effect)?;
        }
        Ok(!linked.is_empty())
    }
}

fn effect(world: &mut Window<'_>, event: Effect) -> Result<(), Error> {
    match event {
        Effect::Mark(at) => world.mark(at)?,
        Effect::Lava(at) => world.schedule_lava(at)?,
        Effect::BlazeSpawner(at) => {
            world.set_block_entity(at, rooms::spawner(at, "minecraft:blaze"))?;
        }
        Effect::Chest { at, loot_seed } => world.set_block_entity(
            at,
            template_entities::loot(at, "minecraft:chests/nether_bridge", loot_seed),
        )?,
    }
    Ok(())
}

impl Progress {
    /// Assemble a complete `structures` compound and update the local
    /// fortress's piece flags. Other families retain their initial tags.
    /// To merge independently saved families, use [`Self::apply`] per owner.
    ///
    /// # Errors
    ///
    /// Rejects invalid targets or duplicate local starts.
    pub fn saved_tag(&self, chunk: [i32; 2], starts: &[Generated]) -> Result<Compound, Error> {
        let mut result = pieces::structures(chunk, starts)?;
        if let Some(owner) = starts
            .iter()
            .find(|start| start.structure() == ID && start.chunk() == chunk)
            && let Some(Tag::Compound(local)) = result.get_mut("starts")
        {
            local.insert(ID.into(), Tag::Compound(self.apply(owner)));
        }
        Ok(result)
    }
}
