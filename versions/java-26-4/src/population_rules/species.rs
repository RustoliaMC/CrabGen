//! Finalization follows region draw order, including draws discarded when
//! an earlier member of the same group determines the visible variant.

use super::{Creature, DataPack, Error, Inhabitant, Resident, SpawnTraits, Xoroshiro, population};
use crate::placement;
use crabgen_worldgen::random::RandomSource;
use std::collections::BTreeSet;

const PIG: [&str; 3] = ["minecraft:big", "minecraft:classic", "minecraft:mini"];
const CHICKEN: [&str; 2] = ["minecraft:classic", "minecraft:picky"];
const COW: [&str; 2] = ["minecraft:classic", "minecraft:moody"];
const WOLF: [&str; 7] = [
    "minecraft:angry",
    "minecraft:big",
    "minecraft:classic",
    "minecraft:cute",
    "minecraft:grumpy",
    "minecraft:puglin",
    "minecraft:sad",
];

#[cfg(test)]
pub(super) const SOUNDS: [&[&str]; 4] = [&PIG, &CHICKEN, &COW, &WOLF];

/// Species-specific choices derived from the region stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Appearance {
    /// No additional appearance fields for polar bears and armadillos.
    Plain,
    /// Chicken, cow or pig.
    Farm {
        /// Namespaced variant ID.
        variant: &'static str,
        /// Namespaced sound variant ID.
        sound: &'static str,
    },
    /// Wolf inheriting its pack's coat.
    Wolf {
        /// Namespaced wolf variant ID.
        variant: &'static str,
        /// Namespaced wolf sound variant ID.
        sound: &'static str,
    },
    /// Fox with an optional item.
    Fox {
        /// Unqualified fox type, red or snow.
        kind: &'static str,
        /// Namespaced item ID for the main hand.
        held: Option<&'static str>,
    },
    /// Rabbit inheriting its group's variant.
    Rabbit {
        /// Numeric `RabbitType`.
        kind: i32,
    },
    /// Sheep with biome-dependent fleece.
    Sheep {
        /// Numeric dye color.
        color: u8,
    },
}

#[derive(Debug)]
pub(super) struct Variants {
    pub(super) polar: BTreeSet<String>,
    cold: BTreeSet<String>,
    warm: BTreeSet<String>,
    snow_fox: BTreeSet<String>,
    white_rabbit: BTreeSet<String>,
    gold_rabbit: BTreeSet<String>,
    jungle: BTreeSet<String>,
    savanna: BTreeSet<String>,
    badlands: BTreeSet<String>,
}

#[derive(Clone, Copy)]
pub(super) struct Habitat {
    farm: &'static str,
    wolf: &'static str,
    fox: &'static str,
    rabbit: Coat,
}

#[derive(Clone, Copy)]
enum Coat {
    White,
    Gold,
    Brown,
}

impl Variants {
    pub(super) fn load(data: &DataPack) -> Result<Self, Error> {
        let tag = |name| placement::biomes(data, &format!("#minecraft:{name}"));
        Ok(Self {
            polar: tag("polar_bears_spawn_on_alternate_blocks")?,
            cold: tag("spawns_cold_variant_farm_animals")?,
            warm: tag("spawns_warm_variant_farm_animals")?,
            snow_fox: tag("spawns_snow_foxes")?,
            white_rabbit: tag("spawns_white_rabbits")?,
            gold_rabbit: tag("spawns_gold_rabbits")?,
            jungle: tag("is_jungle")?,
            savanna: tag("is_savanna")?,
            badlands: tag("is_badlands")?,
        })
    }

    pub(super) fn habitat(&self, biome: &str) -> Habitat {
        Habitat {
            farm: if self.warm.contains(biome) {
                "minecraft:warm"
            } else if self.cold.contains(biome) {
                "minecraft:cold"
            } else {
                "minecraft:temperate"
            },
            wolf: match biome {
                "minecraft:snowy_taiga" => "minecraft:ashen",
                "minecraft:old_growth_pine_taiga" => "minecraft:black",
                "minecraft:old_growth_spruce_taiga" => "minecraft:chestnut",
                "minecraft:grove" => "minecraft:snowy",
                "minecraft:forest" => "minecraft:woods",
                _ if self.jungle.contains(biome) => "minecraft:rusty",
                _ if self.savanna.contains(biome) => "minecraft:spotted",
                _ if self.badlands.contains(biome) => "minecraft:striped",
                _ => "minecraft:pale",
            },
            fox: if self.snow_fox.contains(biome) {
                "snow"
            } else {
                "red"
            },
            rabbit: if self.white_rabbit.contains(biome) {
                Coat::White
            } else if self.gold_rabbit.contains(biome) {
                Coat::Gold
            } else {
                Coat::Brown
            },
        }
    }
}

fn fox_item(region: &mut Xoroshiro) -> Option<&'static str> {
    if region.next_float() >= 0.2 {
        return None;
    }
    let choice = region.next_float();
    Some(if choice < 0.05 {
        "minecraft:emerald"
    } else if choice < 0.2 {
        "minecraft:egg"
    } else if choice < 0.4 {
        if region.next_bool() {
            "minecraft:rabbit_foot"
        } else {
            "minecraft:rabbit_hide"
        }
    } else if choice < 0.6 {
        "minecraft:wheat"
    } else if choice < 0.8 {
        "minecraft:leather"
    } else {
        "minecraft:feather"
    })
}

fn rabbit(coat: Coat, draw: i32) -> i32 {
    match coat {
        Coat::White => {
            if draw < 80 {
                1
            } else {
                3
            }
        }
        Coat::Gold => 4,
        Coat::Brown => match draw {
            0..50 => 0,
            50..90 => 5,
            _ => 2,
        },
    }
}

fn sheep(farm: &str, region: &mut impl RandomSource) -> Result<u8, population::Error> {
    let [first, second, third, fourth, default] = match farm {
        "minecraft:cold" => [8, 7, 0, 12, 15],
        "minecraft:warm" => [7, 8, 0, 15, 12],
        _ => [15, 7, 8, 12, 0],
    };
    Ok(match region.next_int_bound(100)? {
        0..5 => first,
        5..10 => second,
        10..15 => third,
        15..18 => fourth,
        _ if region.next_int_bound(500)? == 499 => 6,
        _ => default,
    })
}

fn sound(
    region: &mut impl RandomSource,
    choices: &[&'static str],
) -> Result<&'static str, population::Error> {
    let invalid = || population::Error::Field("sound variant");
    let count = i32::try_from(choices.len()).map_err(|_| invalid())?;
    let i = usize::try_from(region.next_int_bound(count)?).map_err(|_| invalid())?;
    choices.get(i).copied().ok_or_else(invalid)
}

/// Species-specific draws shared by population groups and village pool placements.
pub(crate) fn farm_profile(
    kind: Creature,
    farm: &'static str,
    region: &mut impl RandomSource,
) -> Result<Appearance, population::Error> {
    let choices: &[&str] = match kind {
        Creature::Chicken => &CHICKEN,
        Creature::Cow => &COW,
        Creature::Pig => &PIG,
        Creature::Sheep => {
            return Ok(Appearance::Sheep {
                color: sheep(farm, region)?,
            });
        }
        _ => return Err(population::Error::Field("farm species")),
    };
    // Priority selection still draws when only one variant qualifies.
    region.next_int_bound(1)?;
    Ok(Appearance::Farm {
        variant: farm,
        sound: sound(region, choices)?,
    })
}

pub(super) fn finalize(
    request: Inhabitant,
    habitat: Habitat,
    previous: Option<Appearance>,
    region: &mut Xoroshiro,
) -> Result<Resident, Error> {
    let kind = request.candidate.group.creature;
    let appearance = match kind {
        Creature::Chicken | Creature::Cow | Creature::Pig | Creature::Sheep => {
            farm_profile(kind, habitat.farm, region)?
        }
        Creature::Wolf => {
            let variant = if let Some(Appearance::Wolf { variant, .. }) = previous {
                variant
            } else {
                region.next_int_bound(1).map_err(population::Error::from)?;
                habitat.wolf
            };
            Appearance::Wolf {
                variant,
                sound: sound(region, &WOLF)?,
            }
        }
        Creature::Fox => {
            let kind = if let Some(Appearance::Fox { kind, .. }) = previous {
                kind
            } else {
                habitat.fox
            };
            Appearance::Fox {
                kind,
                held: fox_item(region),
            }
        }
        Creature::Rabbit => {
            let draw = region
                .next_int_bound(100)
                .map_err(population::Error::from)?;
            let kind = if let Some(Appearance::Rabbit { kind }) = previous {
                kind
            } else {
                rabbit(habitat.rabbit, draw)
            };
            Appearance::Rabbit { kind }
        }
        Creature::PolarBear | Creature::Armadillo => Appearance::Plain,
        other => return Err(Error::Unsupported(other)),
    };
    let accepted = request.candidate.accepted;
    let baby = match kind {
        Creature::Fox => accepted >= 2,
        Creature::Wolf => false,
        Creature::Rabbit | Creature::PolarBear => accepted > 0 && region.next_float() <= 1.0,
        _ => accepted > 0 && region.next_float() <= 0.05,
    };
    Ok(Resident {
        request,
        appearance,
        age: if baby { -24_000 } else { 0 },
        traits: SpawnTraits::draw(region),
    })
}
