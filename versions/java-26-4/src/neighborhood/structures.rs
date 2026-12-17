//! Structure slots in the mutable decoration schedule.

use super::{DecorationChunk, Error, Slot, Window};
use crate::{
    decoration::Entry,
    mineshaft_blocks::{self, Effect, MineshaftBlocks, Progress},
    monument_blocks::{self, MonumentBlocks},
    rooms,
    structures::Tile,
    terrain::Terrain,
};
use crabgen_data::DataPack;
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};

/// A mineshaft loot cart pending entity serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChestMinecart {
    /// Rail block X, Y, Z. Each entity coordinate adds half a block.
    pub at: [i32; 3],
    /// Seed for the abandoned mineshaft loot table.
    pub loot_seed: i64,
}

/// A monument guardian with its original region-stream spawn traits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElderGuardian {
    /// Base position. X and Z acquire a half-block offset when serialized.
    pub at: [i32; 3],
    /// Shared living mob finalization draws.
    pub traits: crate::spawn_traits::SpawnTraits,
}

impl DecorationChunk {
    /// Elder guardian spawn requests in generation order. X and Z
    /// refer to the center of the block. Y is the integer base height.
    #[must_use]
    pub fn elder_guardians(&self) -> &[ElderGuardian] {
        &self.pending.guardians
    }

    /// All loot cart spawn requests in placement order, without ticking.
    #[must_use]
    pub fn chest_minecarts(&self) -> &[ChestMinecart] {
        &self.pending.minecarts
    }
}

/// A structure tile with per-traversal piece state. This diagnostic pass
/// places normal and mesa mineshafts, with optional ocean monuments.
/// Keep this object alive across successive center rows of the same tile.
#[derive(Debug)]
pub struct StructurePass<'a> {
    tile: &'a Tile,
    mines: MineshaftBlocks,
    monuments: Option<MonumentBlocks>,
    progress: Progress,
}

impl<'a> StructurePass<'a> {
    /// Prepare for a fresh, ordered traversal of a tile.
    ///
    /// # Errors
    ///
    /// Rejects mixed seeds and missing or incompatible placement data.
    pub fn new(data: &DataPack, terrain: &Terrain, tile: &'a Tile) -> Result<Self, Error> {
        if tile.seed() != terrain.seed() {
            return Err(Error::Seed {
                tile: tile.seed(),
                terrain: terrain.seed(),
            });
        }
        Ok(Self {
            tile,
            mines: MineshaftBlocks::overworld(data, terrain.blocks())?,
            monuments: None,
            progress: Progress::default(),
        })
    }

    /// Include both ocean monument wings and their internal room graph.
    ///
    /// # Errors
    ///
    /// Rejects mismatched terrain and unavailable monument material rules.
    pub fn with_monuments(mut self, data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        if self.tile.seed() != terrain.seed() {
            return Err(Error::Seed {
                tile: self.tile.seed(),
                terrain: terrain.seed(),
            });
        }
        self.monuments = Some(MonumentBlocks::overworld(
            data,
            terrain.blocks(),
            self.tile.seed(),
        )?);
        Ok(self)
    }

    /// Spawner flags to apply to owner tags after processing all dependents.
    #[must_use]
    pub const fn mineshaft_progress(&self) -> &Progress {
        &self.progress
    }

    pub(super) fn place(
        &mut self,
        world: &mut Window<'_>,
        entry: Entry<'_>,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<Option<Slot>, Error> {
        let monument = match entry.id {
            "minecraft:mineshaft" | "minecraft:mineshaft_mesa" => None,
            "minecraft:monument" if self.monuments.is_some() => self.monuments.as_ref(),
            _ => return Ok(None),
        };
        let terrain = world.features.source.seed();
        if terrain != self.tile.seed() {
            return Err(Error::Seed {
                tile: self.tile.seed(),
                terrain,
            });
        }
        let chunk = world.center();
        let starts = self.tile.linked(chunk, entry.id)?;
        random.set_seed(entry.seed);
        let before = random.count();
        for start in &starts {
            if let Some(building) = monument {
                building.place_with(world, chunk, start, random, monument_effect)?;
            } else {
                self.mines.place_with(
                    world,
                    chunk,
                    start,
                    &mut self.progress,
                    random,
                    mine_effect,
                )?;
            }
        }
        Ok(Some(Slot {
            kind: entry.kind,
            step: entry.step,
            index: entry.index,
            success: !starts.is_empty(),
            draws: random.count().wrapping_sub(before),
        }))
    }
}

fn monument_effect(
    world: &mut Window<'_>,
    effect: monument_blocks::Effect,
) -> Result<(), monument_blocks::Error> {
    use crate::deposits::{DepositWorld, Fluid};
    use monument_blocks::{Effect, Error};
    match effect {
        Effect::WaterTick(at) => world
            .schedule_fluid_tick(at, Fluid::Water, 0)
            .map_err(|_| Error::Effect(at)),
        Effect::ElderGuardian(at) => {
            let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
            let traits = crate::spawn_traits::SpawnTraits::draw(&mut world.region);
            world.chunks[index]
                .pending
                .guardians
                .push(ElderGuardian { at, traits });
            Ok(())
        }
    }
}

fn mine_effect(world: &mut Window<'_>, effect: Effect) -> Result<(), mineshaft_blocks::Error> {
    let at = match effect {
        Effect::Mark(pos)
        | Effect::CaveSpiderSpawner(pos)
        | Effect::ChestMinecart { at: pos, .. } => pos,
    };
    let index = world
        .index(at[0], at[2])
        .ok_or(mineshaft_blocks::Error::Effect(at))?;
    let pending = &mut world.chunks[index].pending;
    match effect {
        Effect::Mark(_) => pending.marks.push(at),
        Effect::CaveSpiderSpawner(_) => {
            pending
                .entities
                .insert(at, rooms::spawner(at, "minecraft:cave_spider"));
        }
        Effect::ChestMinecart { loot_seed, .. } => {
            pending.minecarts.push(ChestMinecart { at, loot_seed });
        }
    }
    Ok(())
}
