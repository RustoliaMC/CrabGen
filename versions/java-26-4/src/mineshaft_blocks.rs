//! Java Edition 26.4 normal and mesa mineshaft block placement.
//!
//! Call once per linked start at the matching structure decoration slot.
//! Preserve reference order, the slot's counted stream and each world's
//! [spawner progress](Progress). Blocks are read live from the destination.

mod corridor;
mod frame;
mod palette;
mod place;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, HeightSource},
    ores::{self, OreWorld},
    pieces::Generated,
    placement,
    templates::{self, Bounds},
};
use crabgen_data::{
    DataPack,
    blocks::{self, BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use frame::Frame;
use palette::{Material, Palette};
use std::collections::BTreeSet;

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

/// Failure while building the mineshaft tables or placing one target.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing biome tag or invalid biome set.
    #[error(transparent)]
    Biomes(#[from] placement::Error),
    /// Missing block or invalid property.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// Invalid rotated block state.
    #[error(transparent)]
    Transform(#[from] templates::Error),
    /// Placement input unavailable.
    #[error(transparent)]
    Input(#[from] decoration::Error),
    /// A live block write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// Invalid random draw.
    #[error(transparent)]
    Draw(#[from] InvalidBound),
    /// The start or child tag has an unsupported value.
    #[error("invalid 26.4 mineshaft field {0}")]
    Field(&'static str),
    /// The effect consumer could not finish an update at this block.
    #[error("mineshaft effect failed at {0:?}")]
    Effect(Pos),
}

/// Side effects additional to direct block writes in the order requested.
/// Every stock mineshaft output is dry, so no fluid tick is scheduled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Queue a fence or wall torch for shape updates.
    Mark(Pos),
    /// Configure the freshly written spawner with a cave spider.
    CaveSpiderSpawner(Pos),
    /// Create a chest minecart centered on this rail with abandoned
    /// mineshaft loot. The caller owns entity insertion and persistence.
    ChestMinecart {
        /// Integer block containing the center of the minecart.
        at: Pos,
        /// Signed seed consumed immediately after the rail orientation.
        loot_seed: i64,
    },
}

/// Ordered side effects collected by [`MineshaftBlocks::place`].
pub type Effects = Vec<Effect>;

/// Mutable cave spider placement flags for a single world. Reuse the same
/// value for every target of an owner, in the intended decoration order.
#[derive(Default, Debug, Clone)]
pub struct Progress {
    spiders: BTreeSet<([i32; 2], usize)>,
}

impl Progress {
    /// Serialize a generated mineshaft with the spawner flags visited so far.
    /// This leaves the immutable geometry shared by workers untouched.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut saved = start.tag();
        if let Some(Tag::List(_, children)) = saved.get_mut("Children") {
            for (index, child) in children.iter_mut().enumerate() {
                if self.spiders.contains(&(start.chunk(), index))
                    && let Tag::Compound(tag) = child
                    && let Some(flag) = tag.get_mut("hps")
                {
                    *flag = Tag::Byte(1);
                }
            }
        }
        saved
    }
}

/// Registry-specific support rules, oriented block states and blocked biomes.
#[derive(Debug)]
pub struct MineshaftBlocks {
    palette: Palette,
    blocked: BTreeSet<String>,
}

impl MineshaftBlocks {
    /// Bind the stock mineshaft palette and validation rules once per registry.
    ///
    /// # Errors
    ///
    /// Returns errors for missing block, support or biome definitions.
    pub fn overworld(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            palette: Palette::load(data, blocks)?,
            blocked: placement::biomes(data, "#minecraft:mineshaft_blocking")?,
        })
    }

    /// Place one linked start in a target chunk. For immediate side effects
    /// between block writes, use [`Self::place_with`].
    ///
    /// # Errors
    ///
    /// Propagates invalid inputs and live reads or writes. Earlier writes,
    /// progress and random draws are retained on failure.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
    ) -> Result<Effects, Error> {
        let mut effects = Vec::new();
        self.place_with(world, chunk, start, progress, random, |_, effect| {
            effects.push(effect);
            Ok(())
        })?;
        Ok(effects)
    }

    /// Place a normal or mesa start and invoke the consumer at each effect.
    /// Use the matching structure slot's stream across all linked starts.
    /// A consumer can initialize a block entity before a subsequent write.
    ///
    /// # Errors
    ///
    /// Stops at the first invalid field, unavailable terrain read, failed
    /// write or rejected effect. No rollback is performed.
    pub fn place_with<W: OreWorld>(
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
            .any(|c| !(-1_875_000..1_875_000).contains(&c))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let wood = match start.structure() {
            "minecraft:mineshaft" => self.palette.oak,
            "minecraft:mineshaft_mesa" => self.palette.dark,
            _ => return Err(Error::Field("structure")),
        };
        let [x, z] = chunk.map(|c| c * 16);
        let clip = Bounds {
            // ChunkGenerator.getWritableArea excludes the bottommost row.
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for (index, tag) in start.children().iter().enumerate() {
            let frame = Frame::parse(tag)?;
            if !frame.intersects(clip) {
                continue;
            }
            let mut piece = Piece {
                rules: self,
                world,
                random,
                sink: &mut sink,
                clip,
                frame,
                wood,
            };
            if piece.blocked()? {
                continue;
            }
            match tag.get("id").and_then(Tag::as_str) {
                Some("minecraft:msroom") => piece.room(tag)?,
                Some("minecraft:mscrossing") => piece.crossing(flag(tag, "tf")?)?,
                Some("minecraft:msstairs") => piece.stairs()?,
                Some("minecraft:mscorridor") => {
                    piece.corridor(tag, progress, (start.chunk(), index))?;
                }
                _ => return Err(Error::Field("id")),
            }
        }
        Ok(())
    }
}

fn flag(tag: &Compound, field: &'static str) -> Result<bool, Error> {
    match tag.get(field) {
        Some(Tag::Byte(0)) => Ok(false),
        Some(Tag::Byte(1)) => Ok(true),
        _ => Err(Error::Field(field)),
    }
}

struct Piece<'a, W, F> {
    rules: &'a MineshaftBlocks,
    world: &'a mut W,
    random: &'a mut Random,
    sink: &'a mut F,
    clip: Bounds,
    frame: Frame,
    wood: palette::Wood,
}
