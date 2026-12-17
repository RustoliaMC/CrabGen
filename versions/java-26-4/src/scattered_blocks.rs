//! Live placement for Java 26.4 buried treasure and scattered structures.
//! Keep one [`Progress`] per world, in structure decoration order.

mod building;
mod desert;
mod hut;
mod jungle;
pub use hut::HutMob;
#[cfg(test)]
mod tests;
mod treasure;
mod well;

pub use crate::template_blocks::Error;
use crate::{
    decoration::{self, HeightSource, states},
    feature_values,
    ores::OreWorld,
    pieces::Generated,
    template_blocks::Effect as TemplateEffect,
    templates::Bounds,
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Apply each effect immediately before any later block writes.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    /// Reuse the template handler for chest loot and block entities.
    Template(TemplateEffect),
    /// Schedule a shape update at this block.
    Mark(Pos),
    /// Finalize and insert a persistent witch at the block center.
    Witch(Pos),
    /// Finalize and insert the hut's persistent cat.
    Cat(Pos),
}

#[derive(Debug, Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
enum Family {
    Treasure,
    Hut,
    Pyramid,
    Temple,
}

impl Family {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "minecraft:buried_treasure" => Some(Self::Treasure),
            "minecraft:swamp_hut" => Some(Self::Hut),
            "minecraft:desert_pyramid" => Some(Self::Pyramid),
            "minecraft:jungle_pyramid" => Some(Self::Temple),
            _ => None,
        }
    }
}

/// Mutable placement progress. Reset between worlds and keep for linked targets.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pieces: BTreeMap<(Family, [i32; 2]), Compound>,
}

impl Progress {
    /// Serialize the start with the latest piece bounds and placement flags.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut saved = start.tag();
        if let Some(kind) = Family::parse(start.structure())
            && let Some(piece) = self.pieces.get(&(kind, start.chunk()))
            && let Some(Tag::List(_, children)) = saved.get_mut("Children")
            && let [child] = children.as_mut_slice()
        {
            *child = Tag::Compound(piece.clone());
        }
        saved
    }
}

/// The pyramid cellar consumes the live region stream separately from the
/// counted structure stream. Do not reseed it between placements.
pub trait ScatteredWorld: OreWorld {
    /// Mutable random source for this decoration region.
    fn region_random(&mut self) -> &mut Xoroshiro;
}

/// Registry-specific placement rules, reusable across workers.
#[derive(Debug)]
pub struct ScatteredBlocks {
    material: Box<[Material]>,
    chests: [StateId; 4],
    sand: StateId,
    hut: hut::Hut,
    seed: i64,
    desert: desert::Desert,
    jungle: jungle::Jungle,
    well: well::Well,
}

#[derive(Debug, Clone, Copy)]
struct Material {
    kind: Kind,
    render: bool,
    air: bool,
    replaceable: bool,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Kind {
    Open,
    Foundation,
    Chest,
    Dispenser,
    Other,
}

impl ScatteredBlocks {
    /// Resolve state predicates and facing variants once per world.
    ///
    /// # Errors
    ///
    /// Rejects missing blocks or inconsistent registry data.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        let info = states::States::load(data, registry)?;
        let mut material = Vec::with_capacity(registry.state_count());
        for number in (0..=u16::MAX).take(registry.state_count()) {
            let state = StateId::new(number);
            let name = registry
                .state(state)
                .ok_or(Error::Field("block"))?
                .name()
                .trim_start_matches("minecraft:");
            let traits = info.get(state)?;
            let kind = match name {
                "chest" => Kind::Chest,
                "dispenser" => Kind::Dispenser,
                "sandstone" | "stone" | "andesite" | "granite" | "diorite" => Kind::Foundation,
                "water" | "lava" => Kind::Open,
                _ if traits.has(states::AIR) => Kind::Open,
                _ => Kind::Other,
            };
            material.push(Material {
                kind,
                render: states::solid_render(name, traits),
                air: traits.has(states::AIR),
                replaceable: traits.has(states::AIR | states::LIQUID)
                    || matches!(name, "glow_lichen" | "seagrass" | "tall_seagrass"),
            });
        }
        let state = |name| registry.default_state(name).ok_or(Error::Field(name));
        let chest = state("chest")?;
        let face = |v| feature_values::replace(registry, chest, "facing", v);
        Ok(Self {
            material: material.into_boxed_slice(),
            chests: [chest, face("east")?, face("south")?, face("west")?],
            sand: state("sand")?,
            hut: hut::Hut::load(registry)?,
            seed,
            desert: desert::Desert::load(registry)?,
            jungle: jungle::Jungle::load(registry)?,
            well: well::Well::load(data, registry)?,
        })
    }

    /// Apply one referenced start in the requested target chunk. Supply
    /// the slot's counted stream without reseeding between starts.
    ///
    /// # Errors
    ///
    /// Rejects inconsistent pieces, unsupported structures, missing reads,
    /// failed writes and failed effects. Discard a failed placement.
    pub fn place_with<W: ScatteredWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        let kind = Family::parse(start.structure()).ok_or(Error::Field("scattered structure"))?;
        let [initial] = start.children() else {
            return Err(Error::Field("Children"));
        };
        let piece = progress
            .pieces
            .entry((kind, start.chunk()))
            .or_insert_with(|| initial.clone());
        let bounds = bounds(piece)?;
        if (0..3).any(|i| bounds.min[i] > clip.max[i] || bounds.max[i] < clip.min[i]) {
            return Ok(());
        }
        let mut stage = Stage {
            table: self,
            world,
            clip,
            random,
            sink: &mut sink,
            frame: building::Frame::parse(bounds, piece)?,
        };
        match kind {
            Family::Treasure => stage.treasure(piece, bounds),
            Family::Hut => stage.hut(piece),
            Family::Pyramid => stage.pyramid(piece),
            Family::Temple => stage.temple(piece),
        }
    }
}

fn bounds(piece: &Compound) -> Result<Bounds, Error> {
    let Some(Tag::IntArray(bb)) = piece.get("BB") else {
        return Err(Error::Field("BB"));
    };
    let [x, y, z, max_x, max_y, max_z] = bb.as_slice() else {
        return Err(Error::Field("BB"));
    };
    let bounds = Bounds {
        min: [*x, *y, *z],
        max: [*max_x, *max_y, *max_z],
    };
    if (0..3).any(|i| {
        bounds.min[i] > bounds.max[i] || bounds.min[i] < -30_000_100 || bounds.max[i] > 30_000_100
    }) {
        return Err(Error::Field("BB"));
    }
    Ok(bounds)
}

struct Stage<'a, W, F> {
    table: &'a ScatteredBlocks,
    world: &'a mut W,
    clip: Bounds,
    frame: building::Frame,
    random: &'a mut Random,
    sink: &'a mut F,
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    fn read(&self, at: Pos) -> Result<(StateId, Material), Error> {
        let state = self
            .world
            .block(at)
            .ok_or(decoration::Error::MissingBlock(at))?;
        let material = self
            .table
            .material
            .get(usize::from(state.get()))
            .ok_or(Error::Field("state"))?;
        Ok((state, *material))
    }

    fn inside(&self, at: Pos) -> bool {
        (0..3).all(|i| (self.clip.min[i]..=self.clip.max[i]).contains(&at[i]))
    }

    fn height(&self, source: HeightSource, at: [i32; 2]) -> Result<i32, Error> {
        let height = self
            .world
            .height(source, at)
            .ok_or(decoration::Error::MissingHeight(source, at))?;
        if !(-64..=320).contains(&height) {
            return Err(Error::Field("height"));
        }
        Ok(height)
    }
}

fn packed([x, y, z]: Pos) -> i64 {
    (i64::from(x) << 38) | ((i64::from(z) & 0x03ff_ffff) << 12) | (i64::from(y) & 0xfff)
}

fn loot_block(at: Pos, state: StateId, table: &str, seed: i64) -> Effect {
    let nbt = Compound::from([
        ("LootTable".into(), Tag::String(table.into())),
        ("LootTableSeed".into(), Tag::Long(seed)),
    ]);
    Effect::Template(TemplateEffect::BlockEntity {
        at,
        state,
        nbt: Box::new(nbt),
    })
}
