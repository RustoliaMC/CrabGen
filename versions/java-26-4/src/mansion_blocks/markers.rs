//! Mansion data markers and their two independent random streams.

use super::{
    Effect, Error, MansionBlocks, OreWorld, Pos, Prepared, Random, RandomSource, Resident,
    Rotation, SpawnTraits, Tag, Xoroshiro, decoration,
};

#[derive(Debug)]
pub(super) struct Resource {
    pub(super) template: Prepared,
    pub(super) markers: Vec<(Pos, Marker)>,
}

impl Resource {
    pub(super) fn new(template: Prepared) -> Result<Self, Error> {
        let mut markers = Vec::new();
        for block in template.ordered(0)? {
            let Some(nbt) = block.nbt else {
                continue;
            };
            if nbt.get("mode").and_then(Tag::as_str) != Some("DATA") {
                continue;
            }
            let marker = match nbt.get("metadata").and_then(Tag::as_str) {
                Some("ChestNorth") => Marker::Chest(0),
                Some("ChestEast") => Marker::Chest(1),
                Some("ChestSouth") => Marker::Chest(2),
                Some("ChestWest") => Marker::Chest(3),
                Some("Mage") => Marker::Mage,
                Some("Warrior") => Marker::Warrior,
                Some("Group of Allays") => Marker::Allays,
                _ => return Err(Error::Field("mansion marker")),
            };
            markers.push((block.at, marker));
        }
        Ok(Self { template, markers })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Marker {
    Chest(usize),
    Mage,
    Warrior,
    Allays,
}

impl Marker {
    pub(super) fn apply<W: OreWorld>(
        self,
        house: &MansionBlocks,
        world: &mut W,
        (at, rotation): (Pos, Rotation),
        random: &mut Random,
        region: &mut impl FnMut(&mut W) -> &mut Xoroshiro,
        sink: &mut impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if let Self::Chest(facing) = self {
            let current = world.block(at).ok_or(decoration::Error::MissingBlock(at))?;
            if house.states.get(current)?.default == house.chest[0] {
                return Ok(());
            }
            // The template mirror affects the marker's position. Its explicit
            // facing rotates independently of the mirror.
            let turns = match rotation {
                Rotation::None => 0,
                Rotation::Clockwise90 => 1,
                Rotation::Clockwise180 => 2,
                Rotation::Counterclockwise90 => 3,
            };
            world.set_block(at, house.chest[(facing + turns) % 4])?;
            return sink(
                world,
                Effect::Loot {
                    at,
                    table: "minecraft:chests/woodland_mansion",
                    loot_seed: random.next_long(),
                },
            );
        }
        if matches!(self, Self::Mage) && !house.difficulty.allows("minecraft:evoker")
            || matches!(self, Self::Warrior) && !house.difficulty.allows("minecraft:vindicator")
        {
            // Creation returned no mob. Vanilla also skips the air write.
            return Ok(());
        }
        let count = if matches!(self, Self::Allays) {
            1 + region(world).next_int_bound(3)?
        } else {
            1
        };
        for _ in 0..count {
            let rng = region(world);
            let profile = match self {
                Self::Warrior => Resident::vindicator(house.difficulty, rng)?,
                Self::Mage => Resident::Evoker(SpawnTraits::draw(rng)),
                Self::Allays => Resident::Allay(SpawnTraits::draw(rng)),
                Self::Chest(_) => return Err(Error::Field("resident marker")),
            };
            sink(world, Effect::Mansion { at, profile })?;
            world.set_block(at, house.air)?;
        }
        Ok(())
    }
}
