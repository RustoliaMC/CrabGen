//! Biome selectors and region-stream draws for riders created in fresh structures.

use super::{Difficulty, Drowned, Error, RandomSource, SpawnTraits};
use crate::{
    placement,
    population::Creature,
    population_rules::{Appearance, farm_profile},
};
use crabgen_data::DataPack;
use std::collections::BTreeSet;

/// Vehicle already submitted to the protochunk, containing the zombie passenger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mount {
    /// Created before zombie equipment, door breaking and private modifiers.
    Chicken {
        /// Region-derived mob bonuses.
        traits: SpawnTraits,
        /// Warm, cold or temperate plumage.
        variant: &'static str,
        /// Namespaced chicken sound variant.
        sound: &'static str,
    },
    /// Created after a drowned has received its trident and private bonuses.
    Nautilus {
        /// Region-derived mob bonuses.
        traits: SpawnTraits,
        /// Namespaced nautilus appearance.
        variant: &'static str,
        /// Initial attack target cooldown in ticks.
        cooldown: i32,
    },
}

impl Mount {
    /// Registry key of the top-level entity saved for this resident.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Chicken { .. } => "minecraft:chicken",
            Self::Nautilus { .. } => "minecraft:zombie_nautilus",
        }
    }

    pub(super) fn chicken(
        farm: &'static str,
        region: &mut impl RandomSource,
    ) -> Result<Self, Error> {
        let Appearance::Farm { variant, sound } = farm_profile(Creature::Chicken, farm, region)?
        else {
            return Err(Error::Field("chicken mount"));
        };
        Ok(Self::Chicken {
            traits: SpawnTraits::draw(region),
            variant,
            sound,
        })
    }

    pub(super) fn nautilus(coral: bool, region: &mut impl RandomSource) -> Result<Self, Error> {
        // Exactly one highest-priority variant is eligible in each biome.
        region.next_int_bound(1)?;
        let cooldown = 2400 + region.next_int_bound(1201)?;
        Ok(Self::Nautilus {
            traits: SpawnTraits::draw(region),
            variant: if coral {
                "minecraft:warm"
            } else {
                "minecraft:temperate"
            },
            cooldown,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Habitat {
    pub farm: &'static str,
    pub river: bool,
    pub coral: bool,
}

impl Habitat {
    pub(super) const OCEAN: Self = Self {
        farm: "minecraft:temperate",
        river: false,
        coral: false,
    };
}

/// Tags shared by village animals, chicken jockeys and drowned markers.
#[derive(Debug)]
#[cfg_attr(test, derive(Default))]
pub struct RiderRules {
    cold: BTreeSet<String>,
    warm: BTreeSet<String>,
    river: BTreeSet<String>,
    coral: BTreeSet<String>,
}

impl RiderRules {
    /// Bind all mount and farm animal variant selectors.
    ///
    /// # Errors
    /// Rejects missing or invalid stock biome tags.
    pub fn load(data: &DataPack) -> Result<Self, Error> {
        Ok(Self {
            warm: placement::biomes(data, "#minecraft:spawns_warm_variant_farm_animals")?,
            cold: placement::biomes(data, "#minecraft:spawns_cold_variant_farm_animals")?,
            river: placement::biomes(data, "#minecraft:more_frequent_drowned_spawns")?,
            coral: placement::biomes(data, "#minecraft:spawns_coral_variant_zombie_nautilus")?,
        })
    }

    pub(super) fn farm(&self, biome: &str) -> Result<&'static str, Error> {
        if self.cold.contains(biome) {
            Ok("minecraft:cold")
        } else if self.warm.contains(biome) {
            Ok("minecraft:warm")
        } else if biome.starts_with("minecraft:") {
            Ok("minecraft:temperate")
        } else {
            Err(Error::Field("biome"))
        }
    }

    /// Draw a drowned profile at the actual marker biome with the live region stream.
    ///
    /// # Errors
    /// Returns an error for invalid biomes, disallowed creation or failed draws.
    pub fn drowned(
        &self,
        region: &mut impl RandomSource,
        difficulty: Difficulty,
        biome: &str,
    ) -> Result<Drowned, Error> {
        let habitat = Habitat {
            farm: self.farm(biome)?,
            river: self.river.contains(biome),
            coral: self.coral.contains(biome),
        };
        Drowned::draw_in(region, difficulty, habitat)
    }
}
