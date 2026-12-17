//! Region draws for fresh 26.4 bastion residents.
use crate::{
    spawn_traits::{Armor, Difficulty, Enchantments, SpawnTraits},
    template_blocks::Error,
    template_entities,
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{LegacyRandom, PositionalRandom, RandomSource};

/// Start the Nether world's region stream at the chunk's minimum X and Z.
/// This profile uses the legacy source even though decoration uses xoroshiro.
#[must_use]
pub fn region_random(seed: i64, [x, z]: [i32; 2]) -> LegacyRandom {
    LegacyRandom::new(seed)
        .fork_positional()
        .by_name("minecraft:worldgen_region_random")
        .fork_positional()
        .at(x.wrapping_mul(16), 0, z.wrapping_mul(16))
}

/// Species-specific placement results for a persistent bastion resident.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// A piglin keeps the source template's weapon.
    Piglin {
        /// Whether the template supplies a crossbow instead of a sword.
        crossbow: bool,
        /// Time until hunting memory expires in ticks.
        cooldown: i32,
        /// Golden armor equipped at head, chest, legs and feet.
        armor: [bool; 4],
        /// Enchantment components for the weapon and any equipped armor.
        enchantments: Enchantments,
    },
    /// A brute remembers its floored position as its Nether home.
    Brute,
    /// A hoglin with its initial age.
    Hoglin {
        /// Baby hoglins have reduced attack damage.
        baby: bool,
    },
}

/// One transformed bastion resident before the application assigns its UUID.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resident {
    /// Species and equipment.
    pub profile: Profile,
    /// Block containing the transformed position.
    pub at: [i32; 3],
    /// Absolute X, Y and Z.
    pub position: [f64; 3],
    /// Final yaw and pitch in degrees.
    pub rotation: [f32; 2],
    /// Follow range and handedness sampled after species setup.
    pub traits: SpawnTraits,
}

impl Resident {
    /// Namespaced entity type for saving and UUID generation.
    #[must_use]
    pub fn id(&self) -> &'static str {
        match self.profile {
            Profile::Piglin { .. } => "minecraft:piglin",
            Profile::Brute => "minecraft:piglin_brute",
            Profile::Hoglin { .. } => "minecraft:hoglin",
        }
    }

    /// Finalize an ordered pool entity effect using the region stream.
    ///
    /// # Errors
    ///
    /// Rejects unsupported template residents or malformed equipment and poses.
    pub fn finalize(nbt: &Compound, region: &mut impl RandomSource) -> Result<Self, Error> {
        Self::finalize_at(nbt, region, Difficulty::default())
    }

    /// Finalize a permitted entity at the specified fresh-world difficulty.
    ///
    /// # Errors
    /// Returns an error for malformed templates or a rejected species.
    pub fn finalize_at(
        nbt: &Compound,
        region: &mut impl RandomSource,
        difficulty: Difficulty,
    ) -> Result<Self, Error> {
        let at = template_entities::placement_position(nbt)?;
        let Some([Tag::Double(x), Tag::Double(y), Tag::Double(z)]) =
            nbt.get("Pos").and_then(Tag::as_list)
        else {
            return Err(Error::Field("Pos"));
        };
        let Some([Tag::Float(yaw), Tag::Float(pitch)]) = nbt.get("Rotation").and_then(Tag::as_list)
        else {
            return Err(Error::Field("Rotation"));
        };
        let profile = match nbt.get("id").and_then(Tag::as_str) {
            Some(id) if !difficulty.allows(id) => return Err(Error::Field("peaceful resident")),
            Some("minecraft:piglin") => piglin(nbt, region, difficulty)?,
            Some("minecraft:piglin_brute") => Profile::Brute,
            Some("minecraft:hoglin") => Profile::Hoglin {
                baby: region.next_float() < 0.2,
            },
            _ => return Err(Error::Field("bastion resident")),
        };
        Ok(Self {
            at,
            profile,
            position: [*x, *y, *z],
            rotation: [*yaw, *pitch],
            traits: SpawnTraits::draw(region),
        })
    }
}

fn piglin(
    nbt: &Compound,
    region: &mut impl RandomSource,
    difficulty: Difficulty,
) -> Result<Profile, Error> {
    let weapon = nbt
        .get("equipment")
        .and_then(Tag::as_compound)
        .and_then(|equipment| equipment.get("mainhand"))
        .and_then(Tag::as_compound)
        .and_then(|hand| hand.get("id"))
        .and_then(Tag::as_str);
    let crossbow = match weapon {
        Some("minecraft:crossbow") => true,
        Some("minecraft:golden_sword") => false,
        _ => return Err(Error::Field("piglin weapon")),
    };
    let cooldown = 600 + region.next_int_bound(1801)?;
    let armor = std::array::from_fn(|_| region.next_float() < 0.1);
    let enchantments = Enchantments::draw(difficulty, weapon, Some(Armor::gold(armor)), region)?;
    Ok(Profile::Piglin {
        crossbow,
        cooldown,
        armor,
        enchantments,
    })
}
