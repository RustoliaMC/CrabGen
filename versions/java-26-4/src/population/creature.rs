//! Species metadata measured with `PopulationVectors` against the 26.4
//! runtime. Both spawn dimensions use the adult type's unscaled f32 size.

use super::Error;
use crate::heightmaps::Kind;

/// Creature types selected by the 26.4 Overworld's initial population tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Creature {
    /// Armadillo.
    Armadillo,
    /// Camel.
    Camel,
    /// Chicken.
    Chicken,
    /// Cow.
    Cow,
    /// Donkey.
    Donkey,
    /// Fox.
    Fox,
    /// Frog.
    Frog,
    /// Goat.
    Goat,
    /// Horse.
    Horse,
    /// Llama.
    Llama,
    /// Mooshroom.
    Mooshroom,
    /// Panda.
    Panda,
    /// Parrot.
    Parrot,
    /// Pig.
    Pig,
    /// Polar bear.
    PolarBear,
    /// Rabbit.
    Rabbit,
    /// Sheep.
    Sheep,
    /// Turtle.
    Turtle,
    /// Wolf.
    Wolf,
}

impl Creature {
    const TYPES: [Self; 19] = [
        Self::Armadillo,
        Self::Camel,
        Self::Chicken,
        Self::Cow,
        Self::Donkey,
        Self::Fox,
        Self::Frog,
        Self::Goat,
        Self::Horse,
        Self::Llama,
        Self::Mooshroom,
        Self::Panda,
        Self::Parrot,
        Self::Pig,
        Self::PolarBear,
        Self::Rabbit,
        Self::Sheep,
        Self::Turtle,
        Self::Wolf,
    ];

    pub(super) fn parse(name: &str) -> Result<Self, Error> {
        Self::TYPES
            .into_iter()
            .find(|kind| kind.id() == name)
            .ok_or_else(|| Error::Creature(name.to_owned()))
    }

    /// Namespaced entity type ID.
    #[must_use]
    pub const fn id(self) -> &'static str {
        self.metadata().0
    }

    /// Full type width used to clamp the X and Z coordinates inside a chunk.
    #[must_use]
    pub const fn width(self) -> f32 {
        self.metadata().1
    }

    /// Height of the collision bounds checked before entity creation.
    #[must_use]
    pub const fn height(self) -> f32 {
        self.metadata().2
    }

    /// Whether to adjust the height using land pathfinding and test on-ground placement.
    #[must_use]
    pub const fn on_ground(self) -> bool {
        !matches!(self, Self::Fox | Self::Panda)
    }

    /// Live map used for the initial surface position.
    #[must_use]
    pub const fn heightmap(self) -> Kind {
        match self {
            Self::Parrot => Kind::MotionBlocking,
            _ => Kind::MotionBlockingNoLeaves,
        }
    }

    const fn metadata(self) -> (&'static str, f32, f32) {
        match self {
            Self::Armadillo => ("minecraft:armadillo", 0.7, 0.65),
            Self::Camel => ("minecraft:camel", 1.7, 2.375),
            Self::Chicken => ("minecraft:chicken", 0.4, 0.7),
            Self::Cow => ("minecraft:cow", 0.9, 1.4),
            Self::Donkey => ("minecraft:donkey", 1.396_484_4, 1.5),
            Self::Fox => ("minecraft:fox", 0.6, 0.7),
            Self::Frog => ("minecraft:frog", 0.5, 0.5),
            Self::Goat => ("minecraft:goat", 0.9, 1.3),
            Self::Horse => ("minecraft:horse", 1.396_484_4, 1.6),
            Self::Llama => ("minecraft:llama", 0.9, 1.87),
            Self::Mooshroom => ("minecraft:mooshroom", 0.9, 1.4),
            Self::Panda => ("minecraft:panda", 1.3, 1.25),
            Self::Parrot => ("minecraft:parrot", 0.5, 0.9),
            Self::Pig => ("minecraft:pig", 0.9, 0.9),
            Self::PolarBear => ("minecraft:polar_bear", 1.4, 1.4),
            Self::Rabbit => ("minecraft:rabbit", 0.49, 0.6),
            Self::Sheep => ("minecraft:sheep", 0.9, 1.3),
            Self::Turtle => ("minecraft:turtle", 1.2, 0.4),
            Self::Wolf => ("minecraft:wolf", 0.6, 0.85),
        }
    }
}
