//! Block placement for 26.4 stronghold starts from [`crate::stronghold`].
//!
//! Pass a shared structure slot stream to all linked starts in reference order.
//! Preserve [`Progress`] across targets for each world.

mod corridors;
mod crossings;
mod library;
mod palette;
mod place;
mod portal;
#[cfg(test)]
mod tests;

use crate::{
    decoration,
    ores::{self, OreWorld},
    pieces::Generated,
    templates::{self, Bounds},
};
use crabgen_data::{
    DataPack,
    blocks::{self, BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use palette::{Material, Palette};
use std::collections::BTreeSet;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;
type Key = ([i32; 2], usize);

/// Failure while binding stronghold states or placing a piece.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid block name or properties.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// Invalid transformation for a directional state.
    #[error(transparent)]
    Transform(#[from] templates::Error),
    /// Missing block or unsupported chunk coordinates.
    #[error(transparent)]
    Input(#[from] decoration::Error),
    /// The live world rejected a placement.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// Unsupported piece field or state.
    #[error("invalid 26.4 stronghold field {0}")]
    Field(&'static str),
    /// A consumer could not handle a side effect.
    #[error("stronghold effect failed at {0:?}")]
    Effect(Pos),
}

/// Ordered callbacks immediately after the corresponding state write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Queue an attachment, fence or bars for postprocessing.
    Mark(Pos),
    /// Schedule a zero-delay water tick.
    Water(Pos),
    /// Schedule a zero-delay lava tick.
    Lava(Pos),
    /// Configure a portal room spawner.
    SilverfishSpawner(Pos),
    /// Initialize the loot data of a newly placed chest.
    Chest {
        /// Block position.
        at: Pos,
        /// Namespaced table identifier.
        loot_table: &'static str,
        /// Signed seed sampled from the structure slot stream.
        loot_seed: i64,
    },
}

/// Per-world placement flags keyed by start owner and ordered child index.
#[derive(Default, Clone, Debug)]
pub struct Progress {
    visited: BTreeSet<Key>,
}

impl Progress {
    /// Save corridor chest and portal spawner flags without modifying geometry.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut saved = start.tag();
        if start.structure() == "minecraft:stronghold"
            && let Some(Tag::List(_, children)) = saved.get_mut("Children")
        {
            for (index, child) in children.iter_mut().enumerate() {
                if self.visited.contains(&(start.chunk(), index))
                    && let Tag::Compound(tag) = child
                {
                    for field in ["Chest", "Mob"] {
                        if let Some(flag) = tag.get_mut(field) {
                            *flag = Tag::Byte(1);
                        }
                    }
                }
            }
        }
        saved
    }
}

/// Per-registry state tables for all stronghold orientations.
#[derive(Debug)]
pub struct StrongholdBlocks {
    palette: [Palette; 4],
    material: Box<[Material]>,
}

impl StrongholdBlocks {
    /// Compile transformed states and block predicates once per registry.
    ///
    /// # Errors
    ///
    /// Fails on unsupported block, state or tag data.
    pub fn overworld(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            palette: Palette::load(blocks)?,
            material: palette::materials(data, blocks)?,
        })
    }

    /// Place one linked start in the given target chunk. Chest orientation
    /// requires live reads up to one block beyond the target's X/Z boundary.
    ///
    /// # Errors
    ///
    /// Fails on invalid fields, missing reads, rejected writes or callback
    /// failure. Prior draws, progress and world changes are retained.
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
        if start.structure() != "minecraft:stronghold" {
            return Err(Error::Field("structure"));
        }
        let [x, z] = chunk.map(|c| c * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for (index, tag) in start.children().iter().enumerate() {
            let frame = Frame::parse(tag)?;
            if !frame.intersects(clip) {
                continue;
            }
            let palette = self.palette.get(frame.direction).ok_or(Error::Field("O"))?;
            let mut piece = Piece {
                world,
                random,
                sink: &mut sink,
                clip,
                frame,
                palette,
                material: &self.material,
            };
            piece.build(tag, progress, (start.chunk(), index))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Frame {
    bounds: Bounds,
    direction: usize,
}

struct Piece<'a, W, F> {
    world: &'a mut W,
    random: &'a mut Random,
    sink: &'a mut F,
    clip: Bounds,
    frame: Frame,
    palette: &'a Palette,
    material: &'a [Material],
}

fn flag(tag: &Compound, field: &'static str) -> Result<bool, Error> {
    match tag.get(field) {
        Some(Tag::Byte(0)) => Ok(false),
        Some(Tag::Byte(1)) => Ok(true),
        _ => Err(Error::Field(field)),
    }
}

fn number(tag: &Compound, field: &'static str) -> Result<i32, Error> {
    tag.get(field)
        .and_then(Tag::as_int)
        .ok_or(Error::Field(field))
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    fn build(&mut self, tag: &Compound, progress: &mut Progress, key: Key) -> Result<(), Error> {
        let entry = tag
            .get("EntryDoor")
            .and_then(Tag::as_str)
            .ok_or(Error::Field("EntryDoor"))?;
        match tag.get("id").and_then(Tag::as_str) {
            Some("minecraft:shfc") => self.filler(number(tag, "Steps")?),
            Some("minecraft:shstart" | "minecraft:shsd") => self.spiral(entry),
            Some("minecraft:shssd") => self.stairs(entry),
            Some("minecraft:shs") => self.straight(entry, flag(tag, "Left")?, flag(tag, "Right")?),
            Some("minecraft:shlt") => self.turn(entry, true),
            Some("minecraft:shrt") => self.turn(entry, false),
            Some("minecraft:shph") => self.prison(entry),
            Some("minecraft:shcc") => self.corridor(entry, flag(tag, "Chest")?, progress, key),
            Some("minecraft:sh5c") => self.five_way(entry, tag),
            Some("minecraft:shrc") => self.crossing(entry, number(tag, "Type")?),
            Some("minecraft:shli") => self.library(entry, flag(tag, "Tall")?),
            Some("minecraft:shpr") => self.portal(flag(tag, "Mob")?, progress, key),
            _ => Err(Error::Field("id")),
        }
    }
}
