//! Stock 26.4 monster rooms. Both placement chains share this algorithm.
//!
//! Reads extend four blocks horizontally and from two below to four
//! above the origin. The caller supplies a live mutable view and a
//! counted feature stream, already positioned by the placement chain.

use crate::{
    decoration::{self, states},
    feature_values, heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};

#[cfg(test)]
mod tests;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// A monster room could not be configured or placed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Registry file missing or invalid.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Unresolved block state.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// Incomplete state predicates.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// Missing protection tag.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// Unexpected configuration or state.
    #[error("invalid 26.4 monster room field {0}")]
    Field(&'static str),
    /// The room could extend outside the valid coordinate range.
    #[error("invalid monster room origin {0:?}")]
    Origin(Pos),
    /// Required state not available.
    #[error("missing monster room input at {0:?}")]
    Read(Pos),
    /// Invalid random bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Material write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// Block entity could not be installed at this position.
    #[error("cannot set monster room block entity at {0:?}")]
    Entity(Pos),
}

/// Live writes with immediate block entity updates.
pub trait RoomWorld: OreWorld {
    /// Attach an unpacked protochunk block entity to the block at absolute
    /// X, Y, Z. Later block replacements must invalidate the old entity.
    ///
    /// # Errors
    ///
    /// Return [`Error::Entity`] if the owning chunk cannot store this record.
    fn set_room_entity(&mut self, at: Pos, entity: Compound) -> Result<(), Error>;
}

#[derive(Debug, Clone, Copy, Default)]
struct Block {
    solid: bool,
    render: bool,
    kind: Material,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
enum Material {
    Air,
    Chest,
    Spawner,
    Protected,
    #[default]
    Ordinary,
}

impl Block {
    fn protected(self) -> bool {
        matches!(
            self.kind,
            Material::Chest | Material::Spawner | Material::Protected
        )
    }
}

/// Immutable lookup tables shared by both configured room placements.
#[derive(Debug)]
pub struct Rooms {
    blocks: Box<[Block]>,
    air: StateId,
    mossy: StateId,
    cobble: StateId,
    spawner: StateId,
    chests: [StateId; 4],
}

// North, east, south, west. Default single chests face north.
const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

#[derive(Clone, Copy)]
struct Room {
    center: Pos,
    radius_x: i32,
    radius_z: i32,
}

impl Room {
    fn boundary(self, x: i32, z: i32) -> bool {
        x.abs() == self.radius_x || z.abs() == self.radius_z
    }

    fn offset(self, x: i32, y: i32, z: i32) -> Pos {
        [self.center[0] + x, self.center[1] + y, self.center[2] + z]
    }
}

impl Rooms {
    /// Resolve chest rotations, solidity and feature protection once per pack.
    ///
    /// # Errors
    ///
    /// Rejects a missing or incompatible stock configuration or block registry.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let spec = data.worldgen("feature", "minecraft:monster_room")?;
        if spec["type"] != "minecraft:monster_room" {
            return Err(Error::Field("type"));
        }
        let info = states::States::load(data, blocks)?;
        let protected = heightmaps::tag(data, blocks, "features_cannot_replace")?;
        let mut entries = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let name = blocks.state(id).ok_or(Error::Field("state"))?.name();
            let path = name
                .strip_prefix("minecraft:")
                .ok_or(Error::Field("namespace"))?;
            let flags = info.get(id)?;
            entries.push(Block {
                solid: flags.has(states::SOLID),
                render: states::solid_render(path, flags),
                kind: match path {
                    "chest" => Material::Chest,
                    "spawner" => Material::Spawner,
                    _ if protected.contains(name) => Material::Protected,
                    _ if flags.has(states::AIR) => Material::Air,
                    _ => Material::Ordinary,
                },
            });
        }
        let state = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let chest = state("chest")?;
        let facing = |value| feature_values::replace(blocks, chest, "facing", value);
        Ok(Self {
            blocks: entries.into_boxed_slice(),
            air: state("cave_air")?,
            mossy: state("mossy_cobblestone")?,
            cobble: state("cobblestone")?,
            spawner: state("spawner")?,
            chests: [chest, facing("east")?, facing("south")?, facing("west")?],
        })
    }

    fn read(&self, world: &impl RoomWorld, pos: Pos) -> Result<Block, Error> {
        let id = world.block(pos).ok_or(Error::Read(pos))?;
        self.blocks
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(pos))
    }

    /// Attempt one room centered on an absolute block position.
    /// Returns false for an unsuitable floor, ceiling or number of entrances.
    /// Every material write requests flag 2. Discard partial writes on failure.
    ///
    /// # Errors
    ///
    /// Rejects invalid origins, missing blocks and failed callbacks.
    pub fn place(
        &self,
        world: &mut impl RoomWorld,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let extent = i32::MIN + 4..=i32::MAX - 4;
        if !extent.contains(&at[0]) || !extent.contains(&at[2]) || !(-64..320).contains(&at[1]) {
            return Err(Error::Origin(at));
        }
        let room = Room {
            center: at,
            radius_x: 3 + random.next_int_bound(2)?,
            radius_z: 3 + random.next_int_bound(2)?,
        };
        if !self.viable(world, room)? {
            return Ok(false);
        }
        self.carve(world, room, random)?;
        for _ in 0..2 {
            self.chest(world, room, random)?;
        }
        let center = self.read(world, at)?;
        if !center.protected() {
            world.set_block(at, self.spawner)?;
        }
        // A chest can occupy the center. If it does, the room still
        // succeeds but there is no mob selection draw.
        if !center.protected() || center.kind == Material::Spawner {
            let mob = match random.next_int_bound(4)? {
                0 => "minecraft:skeleton",
                3 => "minecraft:spider",
                _ => "minecraft:zombie",
            };
            world.set_room_entity(at, spawner(at, mob))?;
        }
        Ok(true)
    }

    fn viable(&self, world: &impl RoomWorld, room: Room) -> Result<bool, Error> {
        let mut openings = 0;
        for x in -room.radius_x..=room.radius_x {
            for z in -room.radius_z..=room.radius_z {
                if !self.read(world, room.offset(x, -1, z))?.solid
                    || !self.read(world, room.offset(x, 4, z))?.solid
                {
                    return Ok(false);
                }
                if room.boundary(x, z)
                    && self.read(world, room.offset(x, 0, z))?.kind == Material::Air
                    && self.read(world, room.offset(x, 1, z))?.kind == Material::Air
                {
                    openings += 1;
                }
            }
        }
        Ok((1..=5).contains(&openings))
    }

    fn carve(
        &self,
        world: &mut impl RoomWorld,
        room: Room,
        random: &mut Random,
    ) -> Result<(), Error> {
        // X first, then descend through each layer before advancing X.
        // Support reads see the previous contents of the block below.
        for x in -room.radius_x..=room.radius_x {
            for y in (-1..=3).rev() {
                for z in -room.radius_z..=room.radius_z {
                    let pos = room.offset(x, y, z);
                    let old = self.read(world, pos)?;
                    if !room.boundary(x, z) && y != -1 {
                        if !old.protected() {
                            world.set_block(pos, self.air)?;
                        }
                    } else if !self.read(world, room.offset(x, y - 1, z))?.solid {
                        // Unsupported walls bypass the protection predicate.
                        world.set_block(pos, self.air)?;
                    } else if old.solid && old.kind != Material::Chest {
                        // Even protected floor blocks advance the stream.
                        let moss = y == -1 && random.next_int_bound(4)? != 0;
                        if !old.protected() {
                            world.set_block(pos, if moss { self.mossy } else { self.cobble })?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn chest(
        &self,
        world: &mut impl RoomWorld,
        room: Room,
        random: &mut Random,
    ) -> Result<(), Error> {
        for _ in 0..3 {
            let mut axis =
                |radius| Ok::<_, InvalidBound>(random.next_int_bound(2 * radius - 1)? + 1 - radius);
            let pos = room.offset(axis(room.radius_x)?, 0, axis(room.radius_z)?);
            if self.read(world, pos)?.kind != Material::Air {
                continue;
            }
            let mut sides = [Block::default(); 4];
            for (slot, [dx, dz]) in sides.iter_mut().zip(SIDES) {
                *slot = self.read(world, [pos[0] + dx, pos[1], pos[2] + dz])?;
            }
            if sides.iter().filter(|b| b.solid).count() != 1 {
                continue;
            }
            world.set_block(pos, self.chests[facing(&sides)])?;
            let mut tag = block_entity(pos, "minecraft:chest");
            tag.insert(
                "LootTable".into(),
                Tag::String("minecraft:chests/simple_dungeon".into()),
            );
            let seed = random.next_long();
            if seed != 0 {
                tag.insert("LootTableSeed".into(), Tag::Long(seed));
            }
            world.set_room_entity(pos, tag)?;
            break;
        }
        Ok(())
    }
}

fn facing(sides: &[Block; 4]) -> usize {
    // The one-solid-neighbor rule rules out multiple opaque walls.
    // An adjacent chest or a translucent support keeps default facing.
    if sides.iter().any(|b| b.kind == Material::Chest) {
        return 0;
    }
    sides
        .iter()
        .position(|b| b.render)
        .map_or(0, |side| (side + 2) % 4)
}

pub(crate) fn block_entity([x, y, z]: Pos, id: &str) -> Compound {
    Compound::from([
        ("id".into(), Tag::String(id.into())),
        ("x".into(), Tag::Int(x)),
        ("y".into(), Tag::Int(y)),
        ("z".into(), Tag::Int(z)),
        ("components".into(), Tag::Compound(Compound::new())),
    ])
}

pub(crate) fn spawner(at: Pos, mob: &str) -> Compound {
    let mut tag = block_entity(at, "minecraft:mob_spawner");
    for (key, value) in [
        ("Delay", 20),
        ("MinSpawnDelay", 200),
        ("MaxSpawnDelay", 800),
        ("SpawnCount", 4),
        ("MaxNearbyEntities", 6),
        ("RequiredPlayerRange", 16),
        ("SpawnRange", 4),
    ] {
        tag.insert(key.into(), Tag::Short(value));
    }
    let entity = Compound::from([("id".into(), Tag::String(mob.into()))]);
    let data = Compound::from([("entity".into(), Tag::Compound(entity))]);
    tag.insert("SpawnData".into(), Tag::Compound(data));
    tag.insert(
        "SpawnPotentials".into(),
        Tag::List(TagType::End, Vec::new()),
    );
    tag
}
