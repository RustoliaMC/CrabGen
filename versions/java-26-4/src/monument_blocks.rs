//! Java Edition 26.4 ocean monument block placement.
//!
//! The saved start describes one building. Its interior is reconstructed
//! from the world seed for placement. The decoration stream belongs to
//! the caller and supplies only per-target variation.

mod building;
mod double;
mod graph;
mod rooms;
mod special;
#[cfg(test)]
mod tests;
mod walls;

use crate::{
    decoration::{self, states},
    ores::{self, OreWorld},
    pieces::Generated,
};
use Paint::{Air, Bricks, Cap, Clear, Dark, Gold, Gray, Lamp, Sponge, Water};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::Tag;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use graph::{Plan, Room};

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];
type Area = [i32; 6];

/// Failure preparing or placing a monument.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid input chunk, placement table or live state.
    #[error(transparent)]
    Input(#[from] decoration::Error),
    /// A live block update failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// A random draw had an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Missing block or invalid monument data.
    #[error("invalid monument field {0}")]
    Field(&'static str),
    /// An effect consumer rejected an update at this position.
    #[error("monument effect failed at {0:?}")]
    Effect(Pos),
}

/// Ordered effects requested during placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Request a source water tick with delay zero.
    WaterTick(Pos),
    /// Spawn an elder guardian centered horizontally at this block's base.
    ElderGuardian(Pos),
}

#[derive(Clone, Copy)]
enum Paint {
    Gray,
    Bricks,
    Dark,
    Lamp,
    Water,
    Air,
    Gold,
    Sponge,
    // Preserve existing water and ice when clearing. A cap replaces
    // only an exact source water state.
    Clear,
    Cap,
}

#[derive(Debug, Clone, Copy)]
struct Material {
    keep: bool,
    replaceable: bool,
}

/// Immutable palette and owner seed shared by a world's monuments.
#[derive(Debug)]
pub struct MonumentBlocks {
    seed: i64,
    palette: [StateId; 8],
    materials: Box<[Material]>,
}

impl MonumentBlocks {
    /// Prepare block lookups for the stock Overworld generator.
    ///
    /// # Errors
    /// Returns an error for an absent block, state or classification rule.
    pub fn overworld(data: &DataPack, blocks: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        let states = states::States::load(data, blocks)?;
        let mut materials = Vec::with_capacity(blocks.state_count());
        for raw in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(raw);
            let info = states.get(id)?;
            let name = blocks
                .state(id)
                .ok_or(Error::Field("state"))?
                .name()
                .trim_start_matches("minecraft:");
            materials.push(Material {
                keep: matches!(name, "ice" | "packed_ice" | "blue_ice" | "water"),
                replaceable: info.has(states::AIR | states::LIQUID)
                    || matches!(name, "glow_lichen" | "seagrass" | "tall_seagrass"),
            });
        }
        let state = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let palette = [
            state("prismarine")?,
            state("prismarine_bricks")?,
            state("dark_prismarine")?,
            state("sea_lantern")?,
            state("water")?,
            state("air")?,
            state("gold_block")?,
            state("wet_sponge")?,
        ];
        Ok(Self {
            seed,
            palette,
            materials: materials.into_boxed_slice(),
        })
    }

    /// Place one linked monument, collecting effects in request order.
    /// Use the same decoration stream for all starts in this registry slot.
    ///
    /// # Errors
    /// Propagates malformed starts and failed world access. No rollback is performed.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
    ) -> Result<Vec<Effect>, Error> {
        let mut effects = Vec::new();
        self.place_with(world, chunk, start, random, |_, effect| {
            effects.push(effect);
            Ok(())
        })?;
        Ok(effects)
    }

    /// Place one linked monument and apply effects between live writes.
    ///
    /// # Errors
    /// Stops at the first invalid field, unavailable block, failed write
    /// or rejected effect. Earlier writes and draws remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if chunk
            .into_iter()
            .any(|c| !(-1_875_000..1_875_000).contains(&c))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let frame = Frame::new(start)?;
        let clip = frame.clip(chunk);
        let mut painter = Painter {
            rules: self,
            world,
            random,
            sink: &mut sink,
            frame,
            clip,
            origin: [0; 3],
        };
        if !painter.overlaps([0, 0, 57, 57]) {
            return Ok(());
        }
        painter.building()?;
        let plan = Plan::new(self.seed, start.chunk())?;
        for &room in &plan.rooms {
            painter.origin = room.origin;
            if painter.overlaps([0, 0, room.size[0] - 1, room.size[2] - 1]) {
                painter.room(room, &plan.doors)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Frame {
    base: Pos,
    direction: i32,
}

impl Frame {
    fn new(start: &Generated) -> Result<Self, Error> {
        let [tag] = start.children() else {
            return Err(Error::Field("Children"));
        };
        if start.structure() != "minecraft:monument"
            || tag.get("id").and_then(Tag::as_str) != Some("minecraft:omb")
        {
            return Err(Error::Field("structure"));
        }
        let direction = tag
            .get("O")
            .and_then(Tag::as_int)
            .filter(|d| (0..4).contains(d))
            .ok_or(Error::Field("O"))?;
        let base = start.bounds().min;
        Ok(Self { base, direction })
    }

    fn world(self, [x, y, z]: Pos) -> Pos {
        let [base_x, base_y, base_z] = self.base;
        match self.direction {
            0 => [base_x + x, base_y + y, base_z + z],
            1 => [base_x + 57 - z, base_y + y, base_z + x],
            2 => [base_x + x, base_y + y, base_z + 57 - z],
            _ => [base_x + z, base_y + y, base_z + x],
        }
    }

    // Mapping the target into building coordinates avoids traversing all
    // 58 by 58 columns for every target chunk.
    fn clip(self, chunk: [i32; 2]) -> [i32; 4] {
        let [x, z] = chunk.map(|column| column * 16);
        let dx = x - self.base[0];
        let dz = z - self.base[2];
        let (base_x, base_z) = match self.direction {
            0 => (dx, dz),
            1 => (dz, 42 - dx),
            2 => (dx, 42 - dz),
            _ => (dz, dx),
        };
        [base_x, base_z, base_x + 15, base_z + 15]
    }
}

struct Painter<'a, W, F> {
    rules: &'a MonumentBlocks,
    world: &'a mut W,
    random: &'a mut Random,
    sink: &'a mut F,
    frame: Frame,
    clip: [i32; 4],
    origin: Pos,
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    fn overlaps(&self, [x, z, x1, z1]: [i32; 4]) -> bool {
        let [base_x, _, base_z] = self.origin;
        let [min_x, min_z, max_x, max_z] = self.clip;
        x + base_x <= max_x && z + base_z <= max_z && x1 + base_x >= min_x && z1 + base_z >= min_z
    }

    fn state(&self, at: Pos) -> Result<(StateId, Material), Error> {
        let id = self
            .world
            .block(at)
            .ok_or(decoration::Error::MissingBlock(at))?;
        let material = self
            .rules
            .materials
            .get(usize::from(id.get()))
            .ok_or(decoration::Error::UnknownState(id))?;
        Ok((id, *material))
    }

    fn fill(&mut self, paint: Paint, [x, y, z, x1, y1, z1]: Area) -> Result<(), Error> {
        let [base_x, base_y, base_z] = self.origin;
        let [min_x, min_z, max_x, max_z] = self.clip;
        let left = (x + base_x).max(min_x);
        let right = (x1 + base_x).min(max_x);
        let front = (z + base_z).max(min_z);
        let back = (z1 + base_z).min(max_z);
        if left > right || front > back {
            return Ok(());
        }
        for height in y + base_y..=y1 + base_y {
            for col in left..=right {
                for row in front..=back {
                    let at = self.frame.world([col, height, row]);
                    let block = match paint {
                        Clear if self.state(at)?.1.keep => continue,
                        Clear if at[1] >= 63 => Air,
                        Clear => Water,
                        Cap if self.state(at)?.0 != self.rules.palette[Water as usize] => continue,
                        Cap => Gray,
                        other => other,
                    };
                    self.world
                        .set_block(at, self.rules.palette[block as usize])?;
                    if matches!(block, Water) {
                        (self.sink)(self.world, Effect::WaterTick(at))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn point(&mut self, paint: Paint, x: i32, y: i32, z: i32) -> Result<(), Error> {
        self.fill(paint, [x, y, z, x, y, z])
    }

    fn elder(&mut self, x: i32, y: i32, z: i32) -> Result<(), Error> {
        if self.overlaps([x, z, x, z]) {
            let [base_x, base_y, base_z] = self.origin;
            let at = self.frame.world([x + base_x, y + base_y, z + base_z]);
            (self.sink)(self.world, Effect::ElderGuardian(at))?;
        }
        Ok(())
    }
}
