//! Finalization follows region draw order, including draws discarded when
//! an earlier member of the same group determines the visible variant.

use super::{
    Creature, DataPack, Error, Gene, Horn, Horse, Inhabitant, Resident, SpawnTraits, Xoroshiro,
    population, profiles,
};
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
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Appearance {
    /// Species without additional appearance rolls.
    Plain,
    /// Group color with independent attributes and markings.
    Horse(Horse),
    /// Donkey with a randomized maximum health.
    Donkey {
        /// Maximum health in hit points.
        health: u8,
    },
    /// Group coat with independent strength and maximum health.
    Llama {
        /// Coat index.
        variant: i32,
        /// Storage strength from one through five.
        strength: i32,
        /// Maximum health in hit points.
        health: u8,
    },
    /// Biome-selected frog and initial brain timer.
    Frog {
        /// Namespaced variant.
        variant: &'static str,
        /// Long jump cooldown in ticks.
        jump: i32,
    },
    /// Initial goat memories, temperament and horn state.
    Goat {
        /// Long jump cooldown in ticks.
        jump: i32,
        /// Ram cooldown in ticks.
        ram: i32,
        /// Whether this is a screaming goat.
        screaming: bool,
        /// Absent horn, if any.
        missing: Option<Horn>,
    },
    /// Independent panda genes.
    Panda {
        /// Main gene.
        main: Gene,
        /// Hidden gene.
        hidden: Gene,
    },
    /// Parrot plumage.
    Parrot {
        /// Color index.
        variant: i32,
    },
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

/// Biome selectors and group rules for accepted initial spawn requests.
#[derive(Debug)]
pub struct SpeciesRules {
    pub(super) polar: BTreeSet<String>,
    cold: BTreeSet<String>,
    cold_frog: BTreeSet<String>,
    warm_frog: BTreeSet<String>,
    warm: BTreeSet<String>,
    snow_fox: BTreeSet<String>,
    white_rabbit: BTreeSet<String>,
    gold_rabbit: BTreeSet<String>,
    jungle: BTreeSet<String>,
    savanna: BTreeSet<String>,
    badlands: BTreeSet<String>,
}

#[derive(Clone, Copy)]
struct Habitat {
    farm: &'static str,
    frog: &'static str,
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

impl SpeciesRules {
    /// Load stock biome selectors from the verified data.
    ///
    /// # Errors
    ///
    /// Propagates missing or malformed biome tags.
    pub fn load(data: &DataPack) -> Result<Self, Error> {
        let tag = |name| placement::biomes(data, &format!("#minecraft:{name}"));
        Ok(Self {
            polar: tag("polar_bears_spawn_on_alternate_blocks")?,
            cold: tag("spawns_cold_variant_farm_animals")?,
            cold_frog: tag("spawns_cold_variant_frogs")?,
            warm_frog: tag("spawns_warm_variant_frogs")?,
            warm: tag("spawns_warm_variant_farm_animals")?,
            snow_fox: tag("spawns_snow_foxes")?,
            white_rabbit: tag("spawns_white_rabbits")?,
            gold_rabbit: tag("spawns_gold_rabbits")?,
            jungle: tag("is_jungle")?,
            savanna: tag("is_savanna")?,
            badlands: tag("is_badlands")?,
        })
    }

    /// Finalize a successful initial population request at its actual biome.
    /// Pass the previous accepted member of this group or `None` for the first.
    /// The region stream must retain all earlier draws in this chunk.
    ///
    /// # Errors
    ///
    /// Rejects inconsistent group order and failed draws.
    pub fn finalize(
        &self,
        request: Inhabitant,
        biome: &str,
        previous: Option<&Resident>,
        region: &mut Xoroshiro,
    ) -> Result<Resident, Error> {
        let candidate = request.candidate;
        if candidate.member >= candidate.group.size || candidate.accepted > candidate.member {
            return Err(Error::Group(candidate.group.creature));
        }
        let prior = match (candidate.accepted, previous) {
            (0, None) => None,
            (accepted, Some(member))
                if member.request.candidate.group == candidate.group
                    && member.request.candidate.member < candidate.member
                    && member.request.candidate.accepted.checked_add(1) == Some(accepted) =>
            {
                Some(member.appearance)
            }
            _ => return Err(Error::Group(candidate.group.creature)),
        };
        finalize(request, self.habitat(biome), prior, region)
    }

    fn habitat(&self, biome: &str) -> Habitat {
        Habitat {
            farm: if self.warm.contains(biome) {
                "minecraft:warm"
            } else if self.cold.contains(biome) {
                "minecraft:cold"
            } else {
                "minecraft:temperate"
            },
            frog: if self.cold_frog.contains(biome) {
                "minecraft:cold"
            } else if self.warm_frog.contains(biome) {
                "minecraft:warm"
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

fn finalize(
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
        Creature::Camel
        | Creature::Mooshroom
        | Creature::Turtle
        | Creature::PolarBear
        | Creature::Armadillo => Appearance::Plain,
        Creature::Horse => Appearance::Horse(Horse::draw(region, previous)?),
        Creature::Donkey => Appearance::Donkey {
            health: profiles::health(region)?,
        },
        Creature::Llama => profiles::llama(region, previous)?,
        Creature::Frog => {
            region.next_int_bound(1).map_err(population::Error::from)?;
            Appearance::Frog {
                variant: habitat.frog,
                jump: 100 + region.next_int_bound(41).map_err(population::Error::from)?,
            }
        }
        Creature::Goat => profiles::goat(region)?,
        Creature::Panda => Appearance::Panda {
            main: Gene::draw(region)?,
            hidden: Gene::draw(region)?,
        },
        Creature::Parrot => Appearance::Parrot {
            variant: region.next_int_bound(5).map_err(population::Error::from)?,
        },
    };
    let baby = juvenile(kind, request.candidate.accepted, region);
    Ok(Resident {
        request,
        appearance,
        age: if baby { -24_000 } else { 0 },
        traits: SpawnTraits::draw(region),
    })
}

fn juvenile(kind: Creature, accepted: u8, region: &mut Xoroshiro) -> bool {
    match kind {
        Creature::Fox => accepted >= 2,
        Creature::Wolf | Creature::Parrot => false,
        Creature::Donkey | Creature::Camel | Creature::Panda => {
            accepted > 0 && region.next_float() <= 0.2
        }
        Creature::Frog => {
            if accepted > 0 {
                region.next_float();
            }
            false
        }
        Creature::Rabbit | Creature::PolarBear => accepted > 0 && region.next_float() <= 1.0,
        _ => accepted > 0 && region.next_float() <= 0.05,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horse_group_inherits_color_without_an_extra_draw() {
        let mut region = Xoroshiro::new(0);
        let mut previous = None;
        for (accepted, (health, variant)) in
            (0_u8..4).zip([(18, 6), (29, 518), (21, 518), (30, 518)])
        {
            let horse = Horse::draw(&mut region, previous).unwrap();
            assert_eq!((horse.health, horse.variant), (health, variant));
            previous = Some(Appearance::Horse(horse));
            assert!(!juvenile(Creature::Horse, accepted, &mut region));
            let _ = SpawnTraits::draw(&mut region);
        }
        assert_eq!(region.next_long(), -7_351_039_056_119_246_452);
    }

    #[test]
    fn parrot_omits_the_age_draw_while_frog_discards_it() {
        let mut region = Xoroshiro::new(0);
        let mut control = Xoroshiro::new(0);
        assert!(!juvenile(Creature::Parrot, 2, &mut region));
        assert!(!juvenile(Creature::Frog, 0, &mut region));
        assert_eq!(region.next_long(), control.next_long());
        assert!(!juvenile(Creature::Frog, 1, &mut region));
        control.next_float();
        assert_eq!(region.next_long(), control.next_long());
    }
}
