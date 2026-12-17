//! Clipped block placement and mutable piece progress.

mod bridges;
mod castle;
mod corridors;
mod palette;

use super::{Bounds, Compound, DataPack, Error, Generated, Pos, Tag, validate};
use crate::{decoration, ores::OreWorld};
use crabgen_data::blocks::{BlockRegistry, StateId};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use palette::{Material, Palette};
use std::collections::BTreeSet;

type Random = WorldgenRandom<Xoroshiro>;
type Key = ([i32; 2], usize);

/// Side effects in exact request order. A source block can request the
/// same fluid tick twice. Deduplication belongs to the receiving tick queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Mark a Nether brick fence for postprocessing.
    Mark(Pos),
    /// Schedule a zero-delay lava tick.
    Lava(Pos),
    /// Initialize a blaze spawner at the just-written position.
    BlazeSpawner(Pos),
    /// Initialize a chest with `minecraft:chests/nether_bridge` loot.
    Chest {
        /// Absolute chest position.
        at: Pos,
        /// Signed seed from the structure decoration stream.
        loot_seed: i64,
    },
}

/// One world's visited chest and spawner flags. Retain across target chunks.
#[derive(Debug, Default, Clone)]
pub struct Progress {
    visited: BTreeSet<Key>,
}

impl Progress {
    /// Serialize the owner with completed chests and spawners. The original
    /// child tags and any unrelated structure are left untouched.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut saved = start.tag();
        if start.structure() == "minecraft:fortress"
            && let Some(Tag::List(_, children)) = saved.get_mut("Children")
        {
            for (index, child) in children.iter_mut().enumerate() {
                if self.visited.contains(&(start.chunk(), index))
                    && let Tag::Compound(tag) = child
                {
                    if let Some(chest) = tag.get_mut("Chest") {
                        *chest = Tag::Byte(0);
                    }
                    if let Some(mob) = tag.get_mut("Mob") {
                        *mob = Tag::Byte(1);
                    }
                }
            }
        }
        saved
    }
}

/// Registry-bound fortress palette, reusable across placements.
#[derive(Debug)]
pub struct FortressBlocks {
    palette: [Palette; 4],
    materials: Box<[Material]>,
}

impl FortressBlocks {
    /// Resolve oriented blocks and downward support predicates.
    ///
    /// # Errors
    ///
    /// Rejects missing registry states or incompatible support data.
    pub fn new(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            palette: Palette::load(blocks)?,
            materials: palette::materials(data, blocks)?,
        })
    }

    /// Visit linked fortresses in reference order, reusing the structure
    /// slot's seeded stream. Chests may query one neighboring block outside
    /// the target. Callbacks follow writes before the next piece can run.
    ///
    /// # Errors
    ///
    /// Fails on invalid starts, unavailable blocks or a rejected effect.
    /// Earlier writes, flags and random draws remain applied.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        validate(chunk, 0)?;
        if start.structure() != "minecraft:fortress" {
            return Err(Error::Field("structure"));
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, 1, z],
            max: [x + 15, 255, z + 15],
        };
        for (index, tag) in start.children().iter().enumerate() {
            let frame = Frame::parse(tag)?;
            if (0..3)
                .any(|i| frame.bounds.min[i] > clip.max[i] || frame.bounds.max[i] < clip.min[i])
            {
                continue;
            }
            let p = self.palette.get(frame.direction).ok_or(Error::Field("O"))?;
            let mut build = Build {
                world,
                random,
                sink: &mut sink,
                p,
                materials: &self.materials,
                clip,
                frame,
            };
            build.build(tag, progress, (start.chunk(), index))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Frame {
    direction: usize,
    bounds: Bounds,
}

impl Frame {
    fn parse(tag: &Compound) -> Result<Self, Error> {
        let Some(Tag::IntArray(bb)) = tag.get("BB") else {
            return Err(Error::Field("BB"));
        };
        let &[x, y, z, x1, y1, z1] = bb.as_slice() else {
            return Err(Error::Field("BB"));
        };
        let bounds = Bounds {
            min: [x, y, z],
            max: [x1, y1, z1],
        };
        for (lo, hi) in bounds.min.into_iter().zip(bounds.max) {
            if lo < -31_000_000 || hi > 31_000_000 || lo > hi || hi - lo >= 19 {
                return Err(Error::Field("BB"));
            }
        }
        let direction = usize::try_from(number(tag, "O")?).map_err(|_| Error::Field("O"))?;
        Ok(Self { direction, bounds })
    }

    fn at(self, [x, y, z]: Pos) -> Pos {
        let Bounds { min, max } = self.bounds;
        let y = min[1] + y;
        match self.direction {
            0 => [min[0] + x, y, min[2] + z],
            1 => [max[0] - z, y, min[2] + x],
            2 => [min[0] + x, y, max[2] - z],
            _ => [min[0] + z, y, min[2] + x],
        }
    }
}

fn number(tag: &Compound, field: &'static str) -> Result<i32, Error> {
    tag.get(field)
        .and_then(Tag::as_int)
        .ok_or(Error::Field(field))
}

fn flag(tag: &Compound, field: &'static str) -> Result<bool, Error> {
    match tag.get(field) {
        Some(Tag::Byte(0)) => Ok(false),
        Some(Tag::Byte(1)) => Ok(true),
        _ => Err(Error::Field(field)),
    }
}

struct Build<'a, W, F> {
    world: &'a mut W,
    random: &'a mut Random,
    sink: &'a mut F,
    p: &'a Palette,
    materials: &'a [Material],
    clip: Bounds,
    frame: Frame,
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Build<'_, W, F> {
    fn build(&mut self, tag: &Compound, progress: &mut Progress, key: Key) -> Result<(), Error> {
        match tag.get("id").and_then(Tag::as_str) {
            Some("minecraft:nebcr") => self.crossing(),
            Some("minecraft:nebs") => self.bridge(),
            Some("minecraft:nebef") => self.end(number(tag, "Seed")?),
            Some("minecraft:nerc") => self.junction(),
            Some("minecraft:nesr") => self.stairs(),
            Some("minecraft:nemt") => self.throne(flag(tag, "Mob")?, progress, key),
            Some("minecraft:nece") => self.castle(false),
            Some("minecraft:necsr") => self.castle(true),
            Some("minecraft:nesc") => self.corridor(false),
            Some("minecraft:nescsc") => self.corridor(true),
            Some("minecraft:nesclt") => self.turn(true, flag(tag, "Chest")?, progress, key),
            Some("minecraft:nescrt") => self.turn(false, flag(tag, "Chest")?, progress, key),
            Some("minecraft:neccs") => self.descent(),
            Some("minecraft:nectb") => self.balcony(),
            _ => Err(Error::Field("id")),
        }
    }

    fn inside(&self, at: Pos) -> bool {
        (0..3).all(|i| (self.clip.min[i]..=self.clip.max[i]).contains(&at[i]))
    }

    fn material(&self, id: StateId) -> Result<Material, Error> {
        self.materials
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("state"))
    }

    fn read(&self, at: Pos) -> Result<Material, Error> {
        self.material(
            self.world
                .block(at)
                .ok_or(decoration::Error::MissingBlock(at))?,
        )
    }

    fn put(&mut self, local: Pos, id: StateId) -> Result<(), Error> {
        let at = self.frame.at(local);
        if !self.inside(at) {
            return Ok(());
        }
        self.world.set_block(at, id)?;
        if self.material(id)?.mark() {
            (self.sink)(self.world, Effect::Mark(at))?;
        } else if id == self.p.lava {
            (self.sink)(self.world, Effect::Lava(at))?;
        }
        Ok(())
    }

    fn fill(&mut self, min: Pos, max: Pos, id: StateId) -> Result<(), Error> {
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                for z in min[2]..=max[2] {
                    self.put([x, y, z], id)?;
                }
            }
        }
        Ok(())
    }

    fn bricks(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        self.fill(min, max, self.p.brick)
    }
    fn clear(&mut self, min: Pos, max: Pos) -> Result<(), Error> {
        self.fill(min, max, self.p.air)
    }

    fn support(&mut self, x: i32, z: i32) -> Result<(), Error> {
        let mut at = self.frame.at([x, -1, z]);
        if self.inside(at) {
            while at[1] > 1 && self.read(at)?.replaceable() {
                self.world.set_block(at, self.p.brick)?;
                at[1] -= 1;
            }
        }
        Ok(())
    }

    fn chest_orientation(&self, [x, y, z]: Pos) -> Result<StateId, Error> {
        let chest = self.p.chest;
        let nearby = [[x, y, z - 1], [x + 1, y, z], [x, y, z + 1], [x - 1, y, z]];
        let mut wall = None;
        for (side, at) in nearby.into_iter().enumerate() {
            let block = self.read(at)?;
            if block.chest() {
                return Ok(chest[0]);
            }
            if block.solid() && wall.replace(side).is_some() {
                wall = None;
                break;
            }
        }
        if let Some(side) = wall {
            return Ok(chest[(side + 2) % 4]);
        }
        for side in [0, 2, 3] {
            if !self.read(nearby[side])?.solid() {
                return Ok(chest[side]);
            }
        }
        Ok(chest[1])
    }

    fn footings(&mut self, last: i32) -> Result<(), Error> {
        for x in 0..=last {
            for z in 0..=last {
                self.support(x, z)?;
            }
        }
        Ok(())
    }
}
