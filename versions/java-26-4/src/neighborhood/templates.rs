//! Structure template dispatch for mutable decoration windows.

use super::{DecorationChunk, Window, springs};
use crate::spawn_traits::Difficulty;
use crate::{
    decoration::PlacementContext,
    igloo_blocks::{self, IglooBlocks},
    mansion_blocks::{self, MansionBlocks},
    marine_blocks::{self, MarineBlocks},
    pieces::Generated,
    relic_blocks::RelicBlocks,
    ruined_portal_blocks::RuinedPortalBlocks,
    scattered_blocks::{self, HutMob, ScatteredWorld},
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
    /// A village template occupant with completed region-stream finalization.
    Village(Box<template_entities::Resident>),
    /// A placed cushion from an abandoned camp.
    Cushion {
        /// Transformed clipping anchor.
        anchor: [i32; 3],
        /// Payload after the template transform.
        nbt: Compound,
    },
    /// A swamp hut witch or cat finalized with the region stream.
    Hut {
        /// Block position of the marker.
        at: [i32; 3],
        /// Persistent resident and generated traits.
        profile: HutMob,
    },
    /// An evoker, vindicator or allay spawned by a mansion marker.
    Mansion {
        /// Position of the marker.
        at: [i32; 3],
        /// Region-scoped finalization results.
        profile: mansion_blocks::Resident,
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
    scattered_progress: scattered_blocks::Progress,
    huts: IglooBlocks,
    hut_progress: igloo_blocks::Progress,
    marine: MarineBlocks,
    sea_progress: marine_blocks::Progress,
    trials: TrialBlocks,
    settlements: SettlementBlocks,
    relics: RelicBlocks,
    mansions: MansionBlocks,
    village: template_entities::VillageRules,
    portals: RuinedPortalBlocks,
}

impl Templates {
    pub(super) fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.marine.difficulty = difficulty;
        self.mansions.difficulty = difficulty;
        self.village.difficulty = difficulty;
    }

    pub(super) fn new(data: &DataPack, source: &Terrain) -> Result<Self, Error> {
        let blocks = source.blocks();
        Ok(Self {
            scattered_progress: scattered_blocks::Progress::default(),
            huts: IglooBlocks::overworld(data, blocks)?,
            hut_progress: igloo_blocks::Progress::default(),
            marine: MarineBlocks::overworld(data, blocks, source.seed())?,
            sea_progress: marine_blocks::Progress::default(),
            trials: TrialBlocks::overworld(data, blocks)?,
            settlements: SettlementBlocks::overworld(data, blocks)?,
            relics: RelicBlocks::overworld(data, blocks, source.seed())?,
            mansions: MansionBlocks::overworld(data, blocks)?,
            village: template_entities::VillageRules::load(data)?,
            portals: RuinedPortalBlocks::overworld(data, blocks)?,
        })
    }

    pub(super) fn supports(id: &str) -> bool {
        matches!(
            id,
            "minecraft:igloo"
                | "minecraft:shipwreck"
                | "minecraft:shipwreck_beached"
                | "minecraft:ocean_ruin_cold"
                | "minecraft:ocean_ruin_warm"
                | "minecraft:trial_chambers"
                | "minecraft:ancient_city"
                | "minecraft:mansion"
                | "minecraft:trail_ruins"
                | "minecraft:pillager_outpost"
        ) || scattered(id)
            || is_settlement(id)
            || id.starts_with("minecraft:ruined_portal")
    }

    pub(super) fn tag(&self, start: &Generated) -> Option<Compound> {
        match start.structure() {
            id if scattered(id) => Some(self.scattered_progress.apply(start)),
            "minecraft:igloo" => Some(self.hut_progress.apply(start)),
            "minecraft:shipwreck"
            | "minecraft:shipwreck_beached"
            | "minecraft:ocean_ruin_cold"
            | "minecraft:ocean_ruin_warm" => Some(self.sea_progress.apply(start)),
            _ => None,
        }
    }

    fn settlement_effect(&self, world: &mut Window<'_>, event: Effect) -> Result<(), Error> {
        let Effect::PoolEntity {
            anchor,
            nbt,
            finalize,
        } = event
        else {
            return effect(world, event);
        };
        let id = nbt
            .get("id")
            .and_then(crabgen_nbt::Tag::as_str)
            .ok_or(Error::Field("entity id"))?;
        if !self.village.difficulty.allows(id) {
            return Ok(());
        }
        // A clipping anchor can differ from the floored entity position.
        let at = template_entities::placement_position(&nbt)?;
        let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
        let mob = if id == "minecraft:cushion" {
            TemplateMob::Cushion { anchor, nbt: *nbt }
        } else {
            let biome = world.biome(at).ok_or(Error::Effect(at))?.to_owned();
            let resident = self
                .village
                .resident(*nbt, finalize, &biome, &mut world.region)?;
            TemplateMob::Village(Box::new(resident))
        };
        world.chunks[index].pending.residents.push(mob);
        Ok(())
    }

    pub(super) fn place(
        &mut self,
        world: &mut Window<'_>,
        start: &Generated,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<(), super::Error> {
        let chunk = world.center();
        let difficulty = self.village.difficulty;
        match start.structure() {
            id if scattered(id) => world.features.scattered.place_with(
                world,
                chunk,
                start,
                &mut self.scattered_progress,
                random,
                |world, event| match event {
                    scattered_blocks::Effect::Witch(_) if !difficulty.allows("minecraft:witch") => {
                        Ok(())
                    }
                    _ => scattered_effect(world, event),
                },
            ),
            "minecraft:igloo" => self.huts.place_with(
                world,
                chunk,
                start,
                &mut self.hut_progress,
                random,
                |world, event| {
                    if let Effect::Entity { nbt, .. } = &event
                        && let Some(id) = nbt.get("id").and_then(crabgen_nbt::Tag::as_str)
                        && !difficulty.allows(id)
                    {
                        return Ok(());
                    }
                    effect(world, event)
                },
            ),
            "minecraft:shipwreck"
            | "minecraft:shipwreck_beached"
            | "minecraft:ocean_ruin_cold"
            | "minecraft:ocean_ruin_warm" => self.marine.place_with(
                world,
                chunk,
                start,
                &mut self.sea_progress,
                random,
                |world, event| marine_effect(world, event, &self.village),
            ),
            "minecraft:mansion" => {
                self.mansions
                    .place_with(world, chunk, start, random, |w| &mut w.region, effect)
            }
            "minecraft:trial_chambers" => {
                self.trials.place_with(world, chunk, start, random, effect)
            }
            id if id.starts_with("minecraft:ruined_portal") => {
                self.portals.place_with(world, chunk, start, random, effect)
            }
            "minecraft:ancient_city" | "minecraft:trail_ruins" | "minecraft:pillager_outpost" => {
                return self.relics.place_with(
                    world,
                    chunk,
                    start,
                    random,
                    |world, event| self.settlement_effect(world, event),
                    feature,
                );
            }
            id if is_settlement(id) => {
                return self.settlements.place_with(
                    world,
                    chunk,
                    start,
                    random,
                    |world, event| self.settlement_effect(world, event),
                    feature,
                );
            }
            _ => Err(Error::Field("structure template family")),
        }?;
        Ok(())
    }
}

fn marine_effect(
    world: &mut Window<'_>,
    event: Effect,
    rules: &template_entities::VillageRules,
) -> Result<(), Error> {
    let Effect::Drowned(at) = event else {
        return effect(world, event);
    };
    let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
    let biome = world.biome(at).ok_or(Error::Effect(at))?.to_owned();
    let profile = rules
        .riders
        .drowned(&mut world.region, rules.difficulty, &biome)?;
    world.chunks[index]
        .pending
        .residents
        .push(TemplateMob::Drowned { at, profile });
    Ok(())
}

fn scattered(id: &str) -> bool {
    matches!(
        id,
        "minecraft:buried_treasure"
            | "minecraft:swamp_hut"
            | "minecraft:desert_pyramid"
            | "minecraft:jungle_pyramid"
    )
}

impl ScatteredWorld for Window<'_> {
    fn region_random(&mut self) -> &mut Xoroshiro {
        &mut self.region
    }
}

pub(super) fn scattered_effect(
    world: &mut Window<'_>,
    event: scattered_blocks::Effect,
) -> Result<(), Error> {
    use scattered_blocks::Effect as Placement;
    let (at, profile) = match event {
        Placement::Template(event) => return effect(world, event),
        Placement::Mark(at) => {
            let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
            world.chunks[index].pending.marks.push(at);
            return Ok(());
        }
        Placement::Witch(at) => (at, HutMob::witch(&mut world.region)),
        Placement::Cat(at) => (at, HutMob::cat(&mut world.region)?),
    };
    let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
    world.chunks[index]
        .pending
        .residents
        .push(TemplateMob::Hut { at, profile });
    Ok(())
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
        |world, leaf, at, stream| features.terminal(world, leaf, at, stream),
    )?;
    Ok(())
}

pub(super) fn effect(world: &mut Window<'_>, effect: Effect) -> Result<(), Error> {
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
        Effect::Entity { anchor, nbt } => {
            let i = index(world, anchor)?;
            world.chunks[i]
                .pending
                .residents
                .push(TemplateMob::Igloo { anchor, nbt: *nbt });
        }
        Effect::Mansion { at, profile } => {
            let i = index(world, at)?;
            world.chunks[i]
                .pending
                .residents
                .push(TemplateMob::Mansion { at, profile });
        }
        Effect::Drowned(_) => return Err(Error::Field("missing marine marker context")),
        Effect::Changed(_) => (), // Every new record is already dirty.
        event => return springs::apply(world, &event),
    }
    Ok(())
}
