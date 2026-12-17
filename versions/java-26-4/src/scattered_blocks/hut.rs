//! Swamp hut architecture and persistent residents.

use super::{
    BlockRegistry, Compound, Effect, Error, OreWorld, RandomSource, Stage, StateId, Tag,
    building::oriented, feature_values,
};
use crate::spawn_traits::SpawnTraits;

/// Outcome of one swamp hut resident spawn on the live region source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HutMob {
    /// The persistent witch.
    Witch(SpawnTraits),
    /// Black cat selected by the hut's structure tag.
    Cat {
        /// Region-derived hand preference and follow range bonus.
        traits: SpawnTraits,
        /// The royal sound variant instead of classic.
        royal: bool,
    },
}

impl HutMob {
    /// Consume the witch's region draws at the placement effect.
    #[must_use]
    pub fn witch(region: &mut impl RandomSource) -> Self {
        Self::Witch(SpawnTraits::draw(region))
    }

    /// Consume the cat's region draws immediately after the witch.
    ///
    /// # Errors
    ///
    /// Propagates a rejected variant or sound draw.
    pub fn cat(region: &mut impl RandomSource) -> Result<Self, Error> {
        let traits = SpawnTraits::draw(region);
        region.next_int_bound(1)?; // Only all_black has priority inside a hut.
        Ok(Self::Cat {
            traits,
            royal: region.next_int_bound(2)? == 1,
        })
    }

    /// Namespaced entity registry ID for the UUID and save record.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Witch(_) => "minecraft:witch",
            Self::Cat { .. } => "minecraft:cat",
        }
    }
}

#[derive(Debug)]
pub(super) struct Hut {
    planks: StateId,
    log: StateId,
    pub fence: StateId,
    air: StateId,
    mushroom: StateId,
    bench: StateId,
    cauldron: StateId,
    roof: [[StateId; 4]; 8],
}

impl Hut {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let get = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let stair = |facing, shape| -> Result<[StateId; 4], Error> {
            let id = feature_values::replace(blocks, get("spruce_stairs")?, "facing", facing)?;
            oriented(blocks, feature_values::replace(blocks, id, "shape", shape)?)
        };
        Ok(Self {
            planks: get("spruce_planks")?,
            log: get("oak_log")?,
            fence: get("oak_fence")?,
            air: get("air")?,
            mushroom: get("potted_red_mushroom")?,
            bench: get("crafting_table")?,
            cauldron: get("cauldron")?,
            roof: [
                stair("north", "straight")?,
                stair("east", "straight")?,
                stair("west", "straight")?,
                stair("south", "straight")?,
                stair("north", "outer_right")?,
                stair("north", "outer_left")?,
                stair("south", "outer_left")?,
                stair("south", "outer_right")?,
            ],
        })
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn hut(&mut self, piece: &mut Compound) -> Result<(), Error> {
        if piece.get("id").and_then(Tag::as_str) != Some("minecraft:tesh") {
            return Err(Error::Field("swamp hut"));
        }
        if !self.average(piece)? {
            return Ok(());
        }
        let hut = &self.table.hut;
        for (min, max) in [
            ([1, 1, 1], [5, 1, 7]),
            ([1, 4, 2], [5, 4, 7]),
            ([2, 1, 0], [4, 1, 0]),
            ([2, 2, 2], [3, 3, 2]),
            ([1, 2, 3], [1, 3, 6]),
            ([5, 2, 3], [5, 3, 6]),
            ([2, 2, 7], [4, 3, 7]),
        ] {
            self.fill(min, max, hut.planks)?;
        }
        for z in [2, 7] {
            for x in [1, 5] {
                self.fill([x, 0, z], [x, 3, z], hut.log)?;
            }
        }
        for (at, state) in [
            ([2, 3, 2], hut.fence),
            ([3, 3, 7], hut.fence),
            ([1, 3, 4], hut.air),
            ([5, 3, 4], hut.air),
            ([5, 3, 5], hut.air),
            ([1, 3, 5], hut.mushroom),
            ([3, 2, 6], hut.bench),
            ([4, 2, 6], hut.cauldron),
            ([1, 2, 1], hut.fence),
            ([5, 2, 1], hut.fence),
        ] {
            self.put(at, state)?;
        }
        let roof = hut.roof.map(|states| states[self.frame.face]);
        self.fill([0, 4, 1], [6, 4, 1], roof[0])?;
        self.fill([0, 4, 2], [0, 4, 7], roof[1])?;
        self.fill([6, 4, 2], [6, 4, 7], roof[2])?;
        self.fill([0, 4, 8], [6, 4, 8], roof[3])?;
        for (at, state) in [
            ([0, 4, 1], roof[4]),
            ([6, 4, 1], roof[5]),
            ([0, 4, 8], roof[6]),
            ([6, 4, 8], roof[7]),
        ] {
            self.put(at, state)?;
        }
        for z in [2, 7] {
            for x in [1, 5] {
                self.column([x, -1, z], hut.log)?;
            }
        }
        let at = self.frame.at([2, 2, 5]);
        for (key, effect) in [("Witch", Effect::Witch(at)), ("Cat", Effect::Cat(at))] {
            match piece.get(key) {
                Some(Tag::Byte(0)) if self.inside(at) => {
                    piece.insert(key.into(), Tag::Byte(1));
                    (self.sink)(self.world, effect)?;
                }
                Some(Tag::Byte(0 | 1)) => (),
                _ => return Err(Error::Field(key)),
            }
        }
        Ok(())
    }
}
