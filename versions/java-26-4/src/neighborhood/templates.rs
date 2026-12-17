//! Structure template dispatch for mutable decoration windows.

use super::{DecorationChunk, Window, springs};
use crate::{
    igloo_blocks::{self, IglooBlocks},
    marine_blocks::{self, MarineBlocks},
    pieces::Generated,
    settlement_blocks::SettlementBlocks,
    template_blocks::{Effect, Error},
    template_entities::{self, Drowned},
    terrain::Terrain,
    trial_blocks::TrialBlocks,
};
use crabgen_data::DataPack;
use crabgen_nbt::Compound;
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

/// Template residents waiting for per-chunk storage and stable identities.
#[derive(Debug)]
#[non_exhaustive]
pub enum TemplateMob {
    /// An igloo resident. NBT carries the transformed position and yaw.
    Igloo {
        /// The integer clipping anchor of the template entity.
        anchor: [i32; 3],
        /// Transformed template payload, without the source UUID.
        nbt: Compound,
    },
    /// A placed cushion from an abandoned camp.
    Cushion {
        /// Transformed clipping anchor.
        anchor: [i32; 3],
        /// Payload after the template transform.
        nbt: Compound,
    },
    /// A persistent drowned from an ocean ruin marker.
    Drowned {
        /// Position of the marker.
        at: [i32; 3],
        /// Finalization results from the placement region stream.
        profile: Drowned,
    },
}

impl DecorationChunk {
    /// Transformed residents of placed templates in insertion order.
    #[must_use]
    pub fn template_mobs(&self) -> &[TemplateMob] {
        &self.pending.residents
    }
}

#[derive(Debug)]
pub(super) struct Templates {
    huts: IglooBlocks,
    hut_progress: igloo_blocks::Progress,
    marine: MarineBlocks,
    sea_progress: marine_blocks::Progress,
    trials: TrialBlocks,
    settlements: SettlementBlocks,
}

impl Templates {
    pub(super) fn new(data: &DataPack, source: &Terrain) -> Result<Self, Error> {
        let blocks = source.blocks();
        Ok(Self {
            huts: IglooBlocks::overworld(data, blocks)?,
            hut_progress: igloo_blocks::Progress::default(),
            marine: MarineBlocks::overworld(data, blocks, source.seed())?,
            sea_progress: marine_blocks::Progress::default(),
            trials: TrialBlocks::overworld(data, blocks)?,
            settlements: SettlementBlocks::overworld(data, blocks)?,
        })
    }

    pub(super) fn supports(id: &str) -> bool {
        matches!(
            id,
            "minecraft:igloo"
                | "minecraft:shipwreck"
                | "minecraft:shipwreck_beached"
                | "minecraft:ocean_ruin_cold"
                | "minecraft:trial_chambers"
        ) || is_settlement(id)
    }

    pub(super) fn tag(&self, start: &Generated) -> Option<Compound> {
        match start.structure() {
            "minecraft:igloo" => Some(self.hut_progress.apply(start)),
            "minecraft:shipwreck" | "minecraft:shipwreck_beached" | "minecraft:ocean_ruin_cold" => {
                Some(self.sea_progress.apply(start))
            }
            _ => None,
        }
    }

    pub(super) fn place(
        &mut self,
        world: &mut Window<'_>,
        start: &Generated,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<(), super::Error> {
        let chunk = world.center();
        match start.structure() {
            "minecraft:igloo" => {
                self.huts
                    .place_with(world, chunk, start, &mut self.hut_progress, random, effect)
            }
            "minecraft:shipwreck" | "minecraft:shipwreck_beached" | "minecraft:ocean_ruin_cold" => {
                self.marine
                    .place_with(world, chunk, start, &mut self.sea_progress, random, effect)
            }
            "minecraft:trial_chambers" => {
                self.trials.place_with(world, chunk, start, random, effect)
            }
            id if is_settlement(id) => {
                return self
                    .settlements
                    .place_with(world, chunk, start, random, effect, feature);
            }
            _ => Err(Error::Field("structure template family")),
        }?;
        Ok(())
    }
}

fn is_settlement(id: &str) -> bool {
    id.starts_with("minecraft:village_") || id.starts_with("minecraft:abandoned_camp_")
}

// Continue the structure slot's stream, even for nested selectors and modifiers.
fn feature(
    world: &mut Window<'_>,
    id: &str,
    at: [i32; 3],
    random: &mut WorldgenRandom<Xoroshiro>,
) -> Result<(), super::Error> {
    let features = world.features;
    features.branches.visit_placed(
        &features.modifiers,
        world,
        id,
        at,
        random,
        |world, leaf, at, stream| features.terminal(world, leaf.id, at, stream),
    )?;
    Ok(())
}

fn effect(world: &mut Window<'_>, effect: Effect) -> Result<(), Error> {
    let index =
        |world: &Window<'_>, at: [i32; 3]| world.index(at[0], at[2]).ok_or(Error::Effect(at));
    match effect {
        Effect::BlockEntity { at, state, nbt } => {
            let entry =
                template_entities::block(world.features.source.blocks(), at, state, Some(*nbt))?;
            if let Some(fields) = entry {
                let i = index(world, at)?;
                world.chunks[i].pending.entities.insert(at, fields);
            }
        }
        Effect::Loot {
            at,
            table,
            loot_seed,
        } => {
            let i = index(world, at)?;
            world.chunks[i]
                .pending
                .entities
                .insert(at, template_entities::loot(at, table, loot_seed));
        }
        Effect::IglooChest { at, loot_seed } => {
            let i = index(world, at)?;
            world.chunks[i].pending.entities.insert(
                at,
                template_entities::loot(at, template_entities::IGLOO_LOOT, loot_seed),
            );
        }
        Effect::PoolEntity { anchor, nbt, .. } => {
            if nbt.get("id").and_then(crabgen_nbt::Tag::as_str) != Some("minecraft:cushion") {
                return Err(Error::Field("settlement resident"));
            }
            let i = index(world, anchor)?;
            world.chunks[i]
                .pending
                .residents
                .push(TemplateMob::Cushion { anchor, nbt: *nbt });
        }
        Effect::Entity { anchor, nbt } => {
            let i = index(world, anchor)?;
            world.chunks[i]
                .pending
                .residents
                .push(TemplateMob::Igloo { anchor, nbt: *nbt });
        }
        Effect::Drowned(at) => {
            let i = index(world, at)?;
            let profile = Drowned::draw(&mut world.region)?;
            world.chunks[i]
                .pending
                .residents
                .push(TemplateMob::Drowned { at, profile });
        }
        Effect::Changed(_) => (), // Every new record is already dirty.
        event => return springs::apply(world, &event),
    }
    Ok(())
}
