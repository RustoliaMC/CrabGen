//! Structure slots in the mutable decoration schedule.

use super::{DecorationChunk, Error, Slot, Window, templates::Templates};
use crate::{
    decoration::Entry,
    mineshaft_blocks::{self, Effect, MineshaftBlocks, Progress},
    monument_blocks::{self, MonumentBlocks},
    pieces::Generated,
    rooms,
    spawn_traits::Difficulty,
    stronghold_blocks::{self, StrongholdBlocks},
    structures::Tile,
    terrain::Terrain,
};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeSet;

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
/// places mineshafts with optional monuments, strongholds and template families.
/// Keep this object alive across successive center rows of the same tile.
#[derive(Debug)]
pub struct StructurePass<'a> {
    tile: &'a Tile,
    mines: MineshaftBlocks,
    monuments: Option<MonumentBlocks>,
    strongholds: Option<StrongholdBlocks>,
    stronghold_progress: stronghold_blocks::Progress,
    progress: Progress,
    templates: Option<Templates>,
    difficulty: Difficulty,
    missing: BTreeSet<String>,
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
            strongholds: None,
            stronghold_progress: stronghold_blocks::Progress::default(),
            progress: Progress::default(),
            templates: None,
            difficulty: Difficulty::default(),
            missing: BTreeSet::new(),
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

    /// Place linked stronghold pieces and retain chest and spawner progress.
    ///
    /// # Errors
    ///
    /// Rejects mismatched terrain or unavailable placement data.
    pub fn with_strongholds(mut self, data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        if terrain.seed() != self.tile.seed() {
            return Err(Error::Seed {
                tile: self.tile.seed(),
                terrain: terrain.seed(),
            });
        }
        self.strongholds = Some(StrongholdBlocks::overworld(data, terrain.blocks())?);
        Ok(self)
    }

    /// Add the supported Overworld template families including ancient cities.
    ///
    /// # Errors
    ///
    /// Rejects mismatched seeds or unavailable version inputs.
    pub fn with_templates(mut self, data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        if terrain.seed() != self.tile.seed() {
            return Err(Error::Seed {
                terrain: terrain.seed(),
                tile: self.tile.seed(),
            });
        }
        let mut templates = Templates::new(data, terrain)?;
        templates.set_difficulty(self.difficulty);
        self.templates = Some(templates);
        Ok(self)
    }

    /// Configure initial resident creation and equipment before traversing the tile.
    /// The default is normal. This setting also applies to subsequently loaded templates.
    #[must_use]
    pub fn with_difficulty(mut self, difficulty: Difficulty) -> Self {
        self.difficulty = difficulty;
        if let Some(templates) = &mut self.templates {
            templates.set_difficulty(difficulty);
        }
        self
    }

    /// Structure families with linked starts that did not receive a placement.
    #[must_use]
    pub fn missing(&self) -> &BTreeSet<String> {
        &self.missing
    }

    /// Apply piece state accumulated across all visited targets to the owner.
    ///
    /// # Errors
    ///
    /// Rejects unknown targets and malformed local start tables.
    pub fn saved_tag(&self, at: [i32; 2]) -> Result<Compound, Error> {
        let mut tag = self.tile.tag(at)?;
        let Some(Tag::Compound(starts)) = tag.get_mut("starts") else {
            return Err(Error::Registry("local starts"));
        };
        for start in self.tile.owned(at)? {
            if let Some(fields) = self.updated_start(start) {
                starts.insert(start.structure().into(), Tag::Compound(fields));
            }
        }
        Ok(tag)
    }

    /// Assemble the `structures` compound at `minecraft:structure_starts`.
    /// Accepts owners in the tile's eight-chunk dependency ring. Capture this
    /// after all placements that can affect the owner's piece flags.
    ///
    /// # Errors
    /// Rejects positions beyond the prepared halo or duplicate local starts.
    pub fn saved_starts(&self, at: [i32; 2]) -> Result<Compound, Error> {
        let mut starts = Compound::new();
        for start in self.tile.owned(at)? {
            let fields = self.updated_start(start).unwrap_or_else(|| start.tag());
            if starts
                .insert(start.structure().into(), Tag::Compound(fields))
                .is_some()
            {
                return Err(Error::Registry("duplicate local start"));
            }
        }
        Ok(Compound::from([
            ("starts".into(), Tag::Compound(starts)),
            ("References".into(), Tag::Compound(Compound::new())),
        ]))
    }

    fn updated_start(&self, start: &Generated) -> Option<Compound> {
        match start.structure() {
            "minecraft:mineshaft" | "minecraft:mineshaft_mesa" => Some(self.progress.apply(start)),
            "minecraft:stronghold" if self.strongholds.is_some() => {
                Some(self.stronghold_progress.apply(start))
            }
            _ => self.templates.as_ref().and_then(|t| t.tag(start)),
        }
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
        if self.tile.is_superflat() != world.features.flat_biome.is_some() {
            return Err(Error::Profile);
        }
        let terrain = world.features.source.seed();
        if terrain != self.tile.seed() {
            return Err(Error::Seed {
                tile: self.tile.seed(),
                terrain,
            });
        }
        let chunk = world.center();
        let starts = self.tile.linked(chunk, entry.id)?;
        let supported = match entry.id {
            "minecraft:mineshaft" | "minecraft:mineshaft_mesa" => true,
            "minecraft:monument" => self.monuments.is_some(),
            "minecraft:stronghold" => self.strongholds.is_some(),
            id => self.templates.is_some() && Templates::supports(id),
        };
        if !supported {
            if !starts.is_empty() {
                self.missing.insert(entry.id.to_owned());
            }
            return Ok(None);
        }
        random.set_seed(entry.seed);
        let before = random.count();
        for start in &starts {
            match entry.id {
                "minecraft:mineshaft" | "minecraft:mineshaft_mesa" => self.mines.place_with(
                    world,
                    chunk,
                    start,
                    &mut self.progress,
                    random,
                    mine_effect,
                )?,
                "minecraft:stronghold" => self
                    .strongholds
                    .as_ref()
                    .ok_or(Error::Registry("stronghold"))?
                    .place_with(
                        world,
                        chunk,
                        start,
                        &mut self.stronghold_progress,
                        random,
                        stronghold_effect,
                    )?,
                "minecraft:monument" => self
                    .monuments
                    .as_ref()
                    .ok_or(Error::Registry("monument"))?
                    .place_with(world, chunk, start, random, |world, event| {
                        monument_effect(world, event, self.difficulty)
                    })?,
                _ => self
                    .templates
                    .as_mut()
                    .ok_or(Error::Registry("structure templates"))?
                    .place(world, start, random)?,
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

fn stronghold_effect(
    world: &mut Window<'_>,
    effect: stronghold_blocks::Effect,
) -> Result<(), stronghold_blocks::Error> {
    use crate::deposits::{DepositWorld, Fluid};
    use stronghold_blocks::{Effect, Error};
    let (at, entity) = match effect {
        Effect::Water(at) | Effect::Lava(at) => {
            let fluid = if matches!(effect, Effect::Water(_)) {
                Fluid::Water
            } else {
                Fluid::Lava
            };
            return world
                .schedule_fluid_tick(at, fluid, 0)
                .map_err(|_| Error::Effect(at));
        }
        Effect::Mark(at) => return world.mark_postprocessing(at).map_err(|_| Error::Effect(at)),
        Effect::Chest {
            at,
            loot_table,
            loot_seed,
        } => (
            at,
            crate::template_entities::loot(at, loot_table, loot_seed),
        ),
        Effect::SilverfishSpawner(at) => (at, rooms::spawner(at, "minecraft:silverfish")),
    };
    let index = world.index(at[0], at[2]).ok_or(Error::Effect(at))?;
    world.chunks[index].pending.entities.insert(at, entity);
    Ok(())
}

fn monument_effect(
    world: &mut Window<'_>,
    effect: monument_blocks::Effect,
    difficulty: Difficulty,
) -> Result<(), monument_blocks::Error> {
    use crate::deposits::{DepositWorld, Fluid};
    use monument_blocks::{Effect, Error};
    match effect {
        Effect::WaterTick(at) => world
            .schedule_fluid_tick(at, Fluid::Water, 0)
            .map_err(|_| Error::Effect(at)),
        Effect::ElderGuardian(_) if !difficulty.allows("minecraft:elder_guardian") => Ok(()),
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
