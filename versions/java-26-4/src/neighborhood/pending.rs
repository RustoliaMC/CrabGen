//! Deferred updates. Generation records requests without advancing the clock.

use super::{DecorationChunk, Window, cell};
use crate::{
    deposits::{DepositWorld, Error, Fluid},
    lake,
    terrain::Chunk,
};

use crabgen_data::blocks::StateId;
use crabgen_nbt::Compound;
use std::collections::BTreeMap;

/// One block update for a future normal-priority tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockTick {
    /// Absolute block X, Y, Z. The queue can contain positions above build height.
    pub at: [i32; 3],
    /// Default state identifying the scheduled block type.
    pub block: StateId,
    /// Stored protochunk delay. Newly scheduled entries always use zero.
    pub delay: u32,
}

/// One queued spring tick. The stock entries use normal priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidTick {
    /// Absolute X, Y, Z in blocks.
    pub at: [i32; 3],
    /// Source fluid to update.
    pub fluid: Fluid,
    /// Stored protochunk delay. Newly scheduled entries always use zero.
    pub delay: u32,
}

#[derive(Debug, Default)]
pub(super) struct Pending {
    pub(super) residents: Vec<super::TemplateMob>,
    pub(super) guardians: Vec<super::ElderGuardian>,
    pub(super) minecarts: Vec<super::ChestMinecart>,
    pub(super) entities: BTreeMap<[i32; 3], Compound>,
    pub(super) marks: Vec<[i32; 3]>,
    fluids: Vec<FluidTick>,
    blocks: Vec<BlockTick>,
}

impl Pending {
    pub(super) fn terrain(terrain: &Chunk) -> Self {
        let [cx, cz] = terrain.position;
        let mut output = Self::default();
        // Reconstruct the original traversal of the terrain builder. Later
        // feature writes append events and may repeat the same coordinate.
        for (x, bx) in (0..16).zip(cx * 16..) {
            for (z, bz) in (0..16).zip(cz * 16..) {
                for (y, by) in (0..384).zip(-64..320).rev() {
                    if terrain.updates[x + z * 16 + y * 256] {
                        output.marks.push([bx, by, bz]);
                    }
                }
            }
        }
        output
    }
    fn schedule_block(&mut self, tick: BlockTick) {
        if !self
            .blocks
            .iter()
            .any(|t| t.at == tick.at && t.block == tick.block)
        {
            // ProtoChunkTicks.schedule creates a new SavedTick with delay 0,
            // independent of the feature's original trigger time.
            self.blocks.push(BlockTick { delay: 0, ..tick });
        }
    }

    fn schedule(&mut self, tick: FluidTick) {
        // ProtoChunkTicks retains the first request per type and position.
        if !self
            .fluids
            .iter()
            .any(|t| t.fluid == tick.fluid && t.at == tick.at)
        {
            self.fluids.push(FluidTick { delay: 0, ..tick });
        }
    }
}

impl DecorationChunk {
    /// Current unpacked protochunk block entities by absolute X, Y, Z.
    /// The game adds the full-chunk packing flag on promotion.
    #[must_use]
    pub fn block_entities(&self) -> &BTreeMap<[i32; 3], Compound> {
        &self.pending.entities
    }

    /// Unique pending block updates in submission order.
    #[must_use]
    pub fn block_ticks(&self) -> &[BlockTick] {
        &self.pending.blocks
    }

    /// Absolute positions awaiting postprocessing, including terrain flags.
    /// Preserve duplicates and order when grouping them into sections.
    #[must_use]
    pub fn postprocessing(&self) -> &[[i32; 3]] {
        &self.pending.marks
    }

    /// Unique pending spring updates in submission order.
    #[must_use]
    pub fn fluid_ticks(&self) -> &[FluidTick] {
        &self.pending.fluids
    }
}

impl Window<'_> {
    fn queue_block(&mut self, at: [i32; 3], state: StateId, delay: u32) -> Option<()> {
        let index = self.index(at[0], at[2])?;
        let block = *self.features.block_types.get(usize::from(state.get()))?;
        self.chunks[index]
            .pending
            .schedule_block(BlockTick { at, block, delay });
        Some(())
    }
}

impl crate::rooms::RoomWorld for Window<'_> {
    fn set_room_entity(
        &mut self,
        at: [i32; 3],
        entity: Compound,
    ) -> Result<(), crate::rooms::Error> {
        let index = self
            .index(at[0], at[2])
            .ok_or(crate::rooms::Error::Entity(at))?;
        self.chunks[index].pending.entities.insert(at, entity);
        Ok(())
    }
}

impl crate::simple_blocks::SimpleWorld for Window<'_> {
    fn schedule_block_tick(
        &mut self,
        at: [i32; 3],
        state: StateId,
        delay: u32,
    ) -> Result<(), crate::simple_blocks::Error> {
        self.queue_block(at, state, delay)
            .ok_or(crate::simple_blocks::Error::Tick(at))
    }
    fn region_bool(&mut self) -> Result<bool, crate::simple_blocks::Error> {
        use crabgen_worldgen::random::RandomSource;
        Ok(self.region.next_bool())
    }
}

impl crate::trees::TreeWorld for Window<'_> {
    fn pale_patch(
        &mut self,
        at: [i32; 3],
        random: &mut crabgen_worldgen::random::WorldgenRandom<crabgen_worldgen::random::Xoroshiro>,
    ) -> Result<(), crate::trees::Error> {
        self.features
            .place(
                self,
                super::dispatch::Handler::Lush,
                "minecraft:pale_moss_patch",
                at,
                random,
            )
            .map(|_| ())
            .map_err(|_| crate::trees::Error::PalePatch(at))
    }

    fn set_tree_block(
        &mut self,
        at: [i32; 3],
        state: StateId,
        flags: u8,
    ) -> Result<(), crate::trees::Error> {
        self.write(at, state, flags)?;
        Ok(())
    }

    fn bee_nest(&mut self, at: [i32; 3], ticks_in_hive: &[u16]) -> Result<(), crate::trees::Error> {
        use crabgen_nbt::{Tag, TagType};
        let index = self
            .index(at[0], at[2])
            .ok_or(crate::trees::Error::BeeNest(at))?;
        let mut nest = crate::rooms::block_entity(at, "minecraft:beehive");
        let bees = ticks_in_hive
            .iter()
            .map(|&ticks| {
                let data = Compound::from([("id".into(), Tag::String("minecraft:bee".into()))]);
                Tag::Compound(Compound::from([
                    ("entity_data".into(), Tag::Compound(data)),
                    ("ticks_in_hive".into(), Tag::Int(i32::from(ticks))),
                    ("min_ticks_in_hive".into(), Tag::Int(600)),
                ]))
            })
            .collect();
        nest.insert("bees".into(), Tag::List(TagType::Compound, bees));
        self.chunks[index].pending.entities.insert(at, nest);
        Ok(())
    }
}

impl lake::LakeWorld for Window<'_> {
    fn schedule_block_tick(
        &mut self,
        at: [i32; 3],
        state: StateId,
        delay: u32,
    ) -> Result<(), lake::Error> {
        self.queue_block(at, state, delay)
            .ok_or(lake::Error::Tick(at))
    }
}

impl DepositWorld for Window<'_> {
    fn mark_postprocessing(&mut self, at: [i32; 3]) -> Result<(), Error> {
        if cell(at).is_none() {
            return Ok(());
        }
        let index = self.index(at[0], at[2]).ok_or(Error::Postprocessing(at))?;
        self.chunks[index].pending.marks.push(at);
        Ok(())
    }

    fn schedule_fluid_tick(&mut self, at: [i32; 3], fluid: Fluid, delay: u32) -> Result<(), Error> {
        let index = self
            .index(at[0], at[2])
            .filter(|_| cell(at).is_some())
            .ok_or(Error::Tick(at))?;
        self.chunks[index]
            .pending
            .schedule(FluidTick { at, fluid, delay });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_marks_keep_column_order_and_descend() {
        let mut terrain = Chunk {
            position: [-1, 1],
            blocks: vec![],
            biomes: vec![],
            updates: vec![false; crate::heightmaps::VOLUME],
        };
        let points = [[-16, 319, 16], [-16, -64, 16], [-16, 8, 31], [-15, 19, 16]];
        for at in points {
            terrain.updates[cell(at).unwrap()] = true;
        }
        assert_eq!(Pending::terrain(&terrain).marks, points);
    }

    #[test]
    fn queued_blocks_preserve_type_and_position_above_the_ceiling() {
        let mut pending = Pending::default();
        let first = BlockTick {
            at: [-1, 320, 16],
            block: StateId::new(1),
            delay: 4,
        };
        let second = BlockTick {
            block: StateId::new(2),
            ..first
        };
        pending.schedule_block(first);
        pending.schedule_block(second);
        pending.schedule_block(BlockTick { delay: 0, ..first });
        assert_eq!(
            pending.blocks,
            [
                BlockTick { delay: 0, ..first },
                BlockTick { delay: 0, ..second }
            ]
        );
    }

    #[test]
    fn tick_deduplication_preserves_order_and_zeroes_delay() {
        let mut pending = Pending::default();
        let first = FluidTick {
            at: [-1, 0, -1],
            fluid: Fluid::Water,
            delay: 1,
        };
        let second = FluidTick {
            fluid: Fluid::Lava,
            ..first
        };
        pending.schedule(first);
        pending.schedule(second);
        pending.schedule(FluidTick { delay: 0, ..first });
        assert_eq!(
            pending.fluids,
            [
                FluidTick { delay: 0, ..first },
                FluidTick { delay: 0, ..second }
            ]
        );
    }
}
