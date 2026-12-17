//! Structure-pool resident finalization before game ticks.
use crate::spawn_traits::{Armor, Difficulty, Enchantments};

use super::{Compound, Error, RandomSource, SpawnTraits, Tag};
use crate::{
    placement,
    population::Creature,
    population_rules::{Appearance, farm_profile},
};
use crabgen_data::DataPack;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

/// An accepted village or outpost pool placement. Region draws have already been taken.
/// A private zombie stream and UUID are supplied separately when saving.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    id: &'static str,
    at: [i32; 3],
    source: Compound,
    profile: VillageProfile,
    traits: Option<SpawnTraits>,
}

impl Resident {
    /// Namespaced entity registry key.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// Actual floored position. Some pool anchors differ from this block.
    #[must_use]
    pub fn at(&self) -> [i32; 3] {
        self.at
    }

    /// Transformed template fields before mob finalization.
    #[must_use]
    pub fn source(&self) -> &Compound {
        &self.source
    }

    /// Species-specific rolls.
    #[must_use]
    pub fn profile(&self) -> VillageProfile {
        self.profile
    }

    /// Inherited or generated follow-range bonus and fresh hand preference.
    /// Armor stands are not mobs and have no traits.
    #[must_use]
    pub fn traits(&self) -> Option<SpawnTraits> {
        self.traits
    }
}

/// Version-specific choices applied to the placed template payload.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum VillageProfile {
    /// Retain villager type, profession, experience and age.
    Villager,
    /// Abandoned village resident.
    Zombie {
        /// Whether the zombie spawns as a juvenile.
        baby: bool,
        /// Optional equipped iron tool or weapon.
        main_hand: Option<&'static str>,
        /// Fresh zombie equipment and difficulty-dependent flags.
        zombie: super::ZombieTraits,
    },
    /// Overwrite the template's original cat variant.
    Cat {
        /// Namespaced appearance.
        variant: &'static str,
        /// Namespaced sound variant.
        sound: &'static str,
    },
    /// Cow, sheep or pig under the shared biome rules.
    Animal(Appearance),
    /// Newly rolled horse coat and attributes.
    Horse {
        /// Encoded color and markings.
        variant: i32,
        /// Maximum health in hit points.
        health: u8,
        /// Base movement speed.
        speed: f64,
        /// Base jump strength.
        jump: f64,
    },
    /// Retain the village or outpost iron golem payload.
    IronGolem,
    /// Initialize a caged outpost allay.
    Allay,
    /// Initialize a bare desert camel.
    Camel,
    /// Keep the armor stand's equipment and pose without consuming draws.
    ArmorStand,
}

/// Biome data shared by village placements on a fresh first day.
#[derive(Debug)]
pub struct VillageRules {
    pub(crate) difficulty: crate::spawn_traits::Difficulty,
    warm: BTreeSet<String>,
    cold: BTreeSet<String>,
}

impl VillageRules {
    /// Set the initial world difficulty for a standalone resident pass.
    #[must_use]
    pub fn with_difficulty(mut self, difficulty: Difficulty) -> Self {
        self.difficulty = difficulty;
        self
    }

    /// Read the farm-animal biome selectors from the verified cache.
    ///
    /// # Errors
    ///
    /// Returns a typed error for missing or invalid biome tags.
    pub fn load(data: &DataPack) -> Result<Self, Error> {
        Ok(Self {
            difficulty: crate::spawn_traits::Difficulty::default(),
            warm: placement::biomes(data, "#minecraft:spawns_warm_variant_farm_animals")?,
            cold: placement::biomes(data, "#minecraft:spawns_cold_variant_farm_animals")?,
        })
    }

    /// Finalize one village or outpost `PoolEntity` inside the placement callback.
    /// Use the live region stream and biome at the actual entity position.
    /// Assumes a full moon outside witch huts,
    /// no Halloween event and no accessible chickens. Handle camp cushions
    /// separately. Discard the stream after any error.
    ///
    /// # Errors
    ///
    /// Rejects bad fields, unknown species, inconsistent finalization flags,
    /// missing biome information and unsupported jockeys.
    pub fn resident(
        &self,
        nbt: Compound,
        finalize: bool,
        biome: &str,
        region: &mut impl RandomSource,
    ) -> Result<Resident, Error> {
        let at = position(&nbt)?;
        let id = nbt
            .get("id")
            .and_then(Tag::as_str)
            .ok_or(Error::Field("id"))?;
        if finalize == (id == "minecraft:armor_stand") {
            return Err(Error::Field("finalize"));
        }
        if !self.difficulty.allows(id) {
            return Err(Error::Field("peaceful resident"));
        }
        // Cats and zombies do the species-specific rolls after common finalization.
        let mut rolls = None;
        let (id, profile) = match id {
            "minecraft:armor_stand" => ("minecraft:armor_stand", VillageProfile::ArmorStand),
            "minecraft:iron_golem" => ("minecraft:iron_golem", VillageProfile::IronGolem),
            "minecraft:allay" => ("minecraft:allay", VillageProfile::Allay),
            "minecraft:camel" => ("minecraft:camel", VillageProfile::Camel),
            "minecraft:horse" => ("minecraft:horse", horse(region)?),
            "minecraft:cat" => {
                rolls = Some(traits(&nbt, id, region)?);
                ("minecraft:cat", cat(region)?)
            }
            "minecraft:villager" => ("minecraft:villager", VillageProfile::Villager),
            "minecraft:zombie_villager" => {
                rolls = Some(traits(&nbt, id, region)?);
                (
                    "minecraft:zombie_villager",
                    zombie(region, self.difficulty)?,
                )
            }
            "minecraft:cow" => self.animal(Creature::Cow, biome, region)?,
            "minecraft:pig" => self.animal(Creature::Pig, biome, region)?,
            "minecraft:sheep" => self.animal(Creature::Sheep, biome, region)?,
            _ => return Err(Error::Species(id.into())),
        };
        if finalize && rolls.is_none() {
            rolls = Some(traits(&nbt, id, region)?);
        }
        Ok(Resident {
            id,
            at,
            source: nbt,
            profile,
            traits: rolls,
        })
    }

    fn animal(
        &self,
        kind: Creature,
        biome: &str,
        region: &mut impl RandomSource,
    ) -> Result<(&'static str, VillageProfile), Error> {
        let farm = if self.cold.contains(biome) {
            "minecraft:cold"
        } else if self.warm.contains(biome) {
            "minecraft:warm"
        } else if biome.starts_with("minecraft:") {
            "minecraft:temperate"
        } else {
            return Err(Error::Field("biome"));
        };
        Ok((
            kind.id(),
            VillageProfile::Animal(farm_profile(kind, farm, region)?),
        ))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "coordinates are floored inside checked world bounds"
)]
pub(crate) fn position(nbt: &Compound) -> Result<[i32; 3], Error> {
    let Some([Tag::Double(x), Tag::Double(y), Tag::Double(z)]) =
        nbt.get("Pos").and_then(Tag::as_list)
    else {
        return Err(Error::Field("Pos"));
    };
    let values = [*x, *y, *z];
    if !values
        .iter()
        .all(|v| (-30_000_000.0..30_000_000.0).contains(v))
    {
        return Err(Error::Field("Pos"));
    }
    Ok(values.map(|v| v.floor() as i32))
}

fn traits(nbt: &Compound, id: &str, region: &mut impl RandomSource) -> Result<SpawnTraits, Error> {
    if id == "minecraft:camel" {
        return Ok(SpawnTraits::draw(region));
    }
    let list = nbt
        .get("attributes")
        .and_then(Tag::as_list)
        .ok_or(Error::Field("attributes"))?;
    for entry in list {
        let fields = entry.as_compound().ok_or(Error::Field("attribute"))?;
        if fields.get("id").and_then(Tag::as_str) != Some("minecraft:follow_range") {
            continue;
        }
        let Some(modifiers) = fields.get("modifiers") else {
            break;
        };
        let Some([Tag::Compound(modifier)]) = modifiers.as_list() else {
            return Err(Error::Field("modifiers"));
        };
        let Some(Tag::Double(bonus)) = modifier.get("amount") else {
            return Err(Error::Field("amount"));
        };
        if !bonus.is_finite()
            || modifier.get("id").and_then(Tag::as_str) != Some("minecraft:random_spawn_bonus")
            || modifier.get("operation").and_then(Tag::as_str) != Some("add_multiplied_base")
        {
            return Err(Error::Field("follow_range"));
        }
        return Ok(SpawnTraits {
            bonus: *bonus,
            left_handed: region.next_float() < 0.05,
        });
    }
    Ok(SpawnTraits::draw(region))
}

fn cat(region: &mut impl RandomSource) -> Result<VillageProfile, Error> {
    // On day zero, moon brightness admits all_black alongside the normal ten.
    let variant = match region.next_int_bound(11)? {
        0 => "minecraft:all_black",
        1 => "minecraft:black",
        2 => "minecraft:british_shorthair",
        3 => "minecraft:calico",
        4 => "minecraft:jellie",
        5 => "minecraft:persian",
        6 => "minecraft:ragdoll",
        7 => "minecraft:red",
        8 => "minecraft:siamese",
        9 => "minecraft:tabby",
        _ => "minecraft:white",
    };
    let sound = if region.next_int_bound(2)? == 0 {
        "minecraft:classic"
    } else {
        "minecraft:royal"
    };
    Ok(VillageProfile::Cat { variant, sound })
}

fn horse(region: &mut impl RandomSource) -> Result<VillageProfile, Error> {
    let crate::population_rules::Horse {
        variant,
        health,
        speed,
        jump,
    } = crate::population_rules::Horse::draw(region, None)?;
    Ok(VillageProfile::Horse {
        variant,
        health,
        speed,
        jump,
    })
}

fn zombie(region: &mut impl RandomSource, difficulty: Difficulty) -> Result<VillageProfile, Error> {
    let (baby, mut zombie) = super::zombie_rolls(region, difficulty)?;
    zombie.armor = Armor::draw(difficulty, region)?;
    let probability = if difficulty == Difficulty::Hard {
        0.05
    } else {
        0.01
    };
    let main_hand = if region.next_float() < probability {
        let item = match region.next_int_bound(6)? {
            0 => "minecraft:iron_sword",
            1 => "minecraft:iron_spear",
            _ => "minecraft:iron_shovel",
        };
        Some(item)
    } else {
        None
    };
    zombie.enchantments = Enchantments::draw(difficulty, main_hand, zombie.armor, region)?;
    Ok(VillageProfile::Zombie {
        baby,
        main_hand,
        zombie,
    })
}
