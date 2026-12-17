//! Separate entity-store records for fresh Java 26.4 Overworld chunks.
//!
//! The caller supplies entities in save order and chooses UUIDs. For new
//! deterministic worlds use [`stable_uuid`]. For comparisons it is possible
//! to retain the reference UUID instead. No files are written.
//!
//! ```
//! use crabgen_app::{
//!     profile::Dimension,
//!     save::entities::{Entity, MINECART, encode, stable_uuid},
//! };
//! use crabgen_java_26_4::neighborhood::ChestMinecart;
//!
//! let cart = ChestMinecart { at: [-1, 30, 0], loot_seed: 42 };
//! let uuid = stable_uuid(12345, Dimension::Overworld, cart.at, MINECART, 0);
//! let record = encode([-1, 0], vec![Entity::minecart(cart, uuid)])?;
//! assert!(record.is_some());
//! # Ok::<(), crabgen_app::save::entities::Error>(())
//! ```

use crate::profile::{Dimension, JAVA_26_4};
use crabgen_java_26_4::{neighborhood::ChestMinecart, spawn_traits::SpawnTraits};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod bastion;
mod city;
mod end_crystal;
mod hut;
mod mansion;
mod riders;
mod settlement;
mod templates;
#[cfg(test)]
mod tests;
mod village;

pub use settlement::CUSHION;
pub use templates::{DROWNED, DrownedAttributes};

/// Registry key of a chest minecart.
pub const MINECART: &str = "minecraft:chest_minecart";
/// Registry key of an elder guardian.
pub const ELDER_GUARDIAN: &str = "minecraft:elder_guardian";

/// Invalid fresh entity input.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The chunk is outside the normal world bounds.
    #[error("invalid entity chunk {0:?}")]
    Chunk([i32; 2]),
    /// Base fields alone exceed the default NBT tag budget.
    #[error("too many entities in a single chunk: {0}")]
    Count(usize),
    /// Nonfinite or invalid mob attributes.
    #[error("invalid fresh mob field {0}")]
    Mob(&'static str),
    /// Unexpected stock template entity data.
    #[error("invalid template entity field {0}")]
    Template(&'static str),
    /// An ordered entity has invalid data, ownership or identity.
    #[error("invalid entity {index}: {reason}")]
    Entry {
        /// Zero-based position in the supplied list.
        index: usize,
        /// Violated constraint.
        reason: &'static str,
    },
}

/// Derive a reproducible version 8 UUID as four big-endian signed NBT integers.
///
/// Use the canonical namespaced type ID and floored absolute block X, Y, Z.
/// The ordinal is zero-based among entities at that block of that type in
/// stable placement order. Schedule and worker IDs never enter this hash.
/// No world generation random stream is consumed.
#[must_use]
pub fn stable_uuid(
    seed: i64,
    dimension: Dimension,
    at: [i32; 3],
    id: &str,
    ordinal: u32,
) -> [i32; 4] {
    let dimension = match dimension {
        Dimension::Overworld => "minecraft:overworld",
        Dimension::Nether => "minecraft:the_nether",
        Dimension::End => "minecraft:the_end",
    };
    let mut hash = Sha256::new();
    hash.update(b"CrabGen/entity/v1\0");
    hash.update(seed.to_be_bytes());
    hash.update((dimension.len() as u64).to_be_bytes());
    hash.update(dimension.as_bytes());
    for coordinate in at {
        hash.update(coordinate.to_be_bytes());
    }
    hash.update((id.len() as u64).to_be_bytes());
    hash.update(id.as_bytes());
    hash.update(ordinal.to_be_bytes());
    uuid_words(hash.finalize().into())
}

fn uuid_words(mut bytes: [u8; 32]) -> [i32; 4] {
    bytes[6] = 0x80 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    let (words, _) = bytes.as_chunks::<4>();
    std::array::from_fn(|i| i32::from_be_bytes(words[i]))
}

/// Common living mob state immediately after spawn finalization. Species
/// can extend the resulting compound before passing it to [`Entity`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mob {
    /// Initial health, in hit points.
    pub health: f32,
    /// Base value before the random modifier.
    pub follow_range: f64,
    /// World-region random results for this spawn.
    pub traits: SpawnTraits,
    /// Whether the mob persists away from players.
    pub persistent: bool,
    /// Whether the mob can pick up dropped items.
    pub can_pick_up_loot: bool,
}

impl Mob {
    /// Construct the shared 26.4 mob fields. The caller adds species
    /// data, any extra attributes and any non-default brain memories.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite values, nonpositive health and negative range.
    pub fn fields(self) -> Result<Compound, Error> {
        if !self.health.is_finite() || self.health <= 0.0 {
            return Err(Error::Mob("Health"));
        }
        let follow = follow_range(self.follow_range, self.traits.bonus)?;
        let brain = Compound::from([("memories".into(), Tag::Compound(Compound::new()))]);
        Ok(Compound::from([
            ("AbsorptionAmount".into(), Tag::Float(0.0)),
            ("Brain".into(), Tag::Compound(brain)),
            (
                "CanPickUpLoot".into(),
                Tag::Byte(i8::from(self.can_pick_up_loot)),
            ),
            ("DeathTime".into(), Tag::Short(0)),
            ("FallFlying".into(), Tag::Byte(0)),
            ("Health".into(), Tag::Float(self.health)),
            ("HurtTime".into(), Tag::Short(0)),
            (
                "LeftHanded".into(),
                Tag::Byte(i8::from(self.traits.left_handed)),
            ),
            (
                "PersistenceRequired".into(),
                Tag::Byte(i8::from(self.persistent)),
            ),
            (
                "attributes".into(),
                Tag::List(TagType::Compound, vec![follow]),
            ),
            (
                "current_impulse_context_reset_grace_time".into(),
                Tag::Int(0),
            ),
        ]))
    }
}

fn follow_range(base: f64, bonus: f64) -> Result<Tag, Error> {
    if !base.is_finite() || base < 0.0 || !bonus.is_finite() {
        return Err(Error::Mob("follow_range"));
    }
    let modifier = Tag::Compound(Compound::from([
        (
            "id".into(),
            Tag::String("minecraft:random_spawn_bonus".into()),
        ),
        (
            "operation".into(),
            Tag::String("add_multiplied_base".into()),
        ),
        ("amount".into(), Tag::Double(bonus)),
    ]));
    let follow = Tag::Compound(Compound::from([
        ("id".into(), Tag::String("minecraft:follow_range".into())),
        ("base".into(), Tag::Double(base)),
        (
            "modifiers".into(),
            Tag::List(TagType::Compound, vec![modifier]),
        ),
    ]));
    Ok(follow)
}

/// Fresh entity with its final type-specific fields. The
/// encoder adds the standard position, rotation, identity and initial
/// motion and damage fields. No implicit mob or species data is added.
#[derive(Debug, PartialEq)]
pub struct Entity<'a> {
    /// Namespaced vanilla entity ID.
    pub id: &'a str,
    /// UUID words in NBT order.
    pub uuid: [i32; 4],
    /// Absolute X, Y, Z in blocks.
    pub position: [f64; 3],
    /// Yaw and pitch, in degrees.
    pub rotation: [f32; 2],
    /// Additional fields including any [`Mob`] payload.
    pub fields: Compound,
}

impl Entity<'static> {
    /// Supply the rail location and signed loot seed from mineshaft placement.
    #[must_use]
    pub fn minecart(request: ChestMinecart, uuid: [i32; 4]) -> Self {
        let mut fields = Compound::from([
            (
                "LootTable".into(),
                Tag::String("minecraft:chests/abandoned_mineshaft".into()),
            ),
            ("FlippedRotation".into(), Tag::Byte(0)),
            // AbstractMinecart writes its firstTick flag under this key.
            ("HasTicked".into(), Tag::Byte(1)),
        ]);
        if request.loot_seed != 0 {
            fields.insert("LootTableSeed".into(), Tag::Long(request.loot_seed));
        }
        Self {
            id: MINECART,
            uuid,
            position: request.at.map(|v| f64::from(v) + 0.5),
            rotation: [0.0; 2],
            fields,
        }
    }

    /// Supply the monument's block position and traits drawn at placement.
    ///
    /// # Errors
    ///
    /// Rejects a nonfinite follow-range modifier.
    pub fn elder_guardian(
        at: [i32; 3],
        uuid: [i32; 4],
        traits: SpawnTraits,
    ) -> Result<Self, Error> {
        let [x, y, z] = at.map(f64::from);
        let fields = Mob {
            health: 80.0,
            follow_range: 16.0,
            traits,
            persistent: true,
            can_pick_up_loot: false,
        }
        .fields()?;
        Ok(Self {
            id: ELDER_GUARDIAN,
            uuid,
            position: [x + 0.5, y, z + 0.5],
            rotation: [0.0; 2],
            fields,
        })
    }
}

/// Build one in-memory 26.4 entity slot, or return `None` for an unoccupied
/// chunk. Preserve caller order, nested payloads and supplied UUIDs. The
/// provider is responsible for species-specific fields, registry membership
/// and global UUID uniqueness. Apply bounded [`crabgen_nbt::encode`] before
/// writing to Anvil.
///
/// # Errors
///
/// Rejects invalid chunk coordinates, nonfinite positions or angles, wrong
/// ownership, malformed passenger identities, repeated UUIDs within the slot
/// and conflicting base fields.
pub fn encode(chunk: [i32; 2], entities: Vec<Entity<'_>>) -> Result<Option<Document>, Error> {
    if chunk
        .into_iter()
        .any(|c| !(-1_875_000..1_875_000).contains(&c))
    {
        return Err(Error::Chunk(chunk));
    }
    if entities.is_empty() {
        return Ok(None);
    }
    // Each entity requires a compound and at least 19 base tags.
    if entities.len() > Limits::default().max_tags / 20 {
        return Err(Error::Count(entities.len()));
    }
    let [min_x, min_z] = chunk.map(|v| f64::from(v * 16));
    let mut seen = BTreeSet::new();
    let mut entries = Vec::with_capacity(entities.len());
    for (index, entity) in entities.into_iter().enumerate() {
        let invalid = |reason| Error::Entry { index, reason };
        let [x, y, z] = entity.position;
        if !(min_x..min_x + 16.0).contains(&x)
            || !(min_z..min_z + 16.0).contains(&z)
            || !y.is_finite()
        {
            return Err(invalid("invalid position or wrong chunk"));
        }
        if !entity.rotation.iter().all(|v| v.is_finite()) {
            return Err(invalid("nonfinite rotation"));
        }
        if !entity.id.strip_prefix("minecraft:").is_some_and(|path| {
            !path.is_empty()
                && path
                    .bytes()
                    .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || v == b'_')
        }) {
            return Err(invalid("invalid vanilla type"));
        }
        if !seen.insert(entity.uuid) {
            return Err(invalid("duplicate UUID"));
        }
        if let Some(passengers) = entity.fields.get("Passengers") {
            riders::register(passengers, &mut seen, index)?;
        }
        entries.push(entry(entity, index)?);
    }
    let root = Compound::from([
        ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
        ("Position".into(), Tag::IntArray(chunk.to_vec())),
        ("Entities".into(), Tag::List(TagType::Compound, entries)),
    ]);
    Ok(Some(Document {
        name: String::new(),
        root,
    }))
}

fn entry(entity: Entity<'_>, index: usize) -> Result<Tag, Error> {
    let invalid = |reason| Error::Entry { index, reason };
    let mut fields = entity.fields;
    let [motion, fire, ground] = templates::base(entity.id, &mut fields)?;
    for (key, value) in [
        ("id", Tag::String(entity.id.into())),
        ("UUID", Tag::IntArray(entity.uuid.to_vec())),
        (
            "Pos",
            Tag::List(TagType::Double, entity.position.map(Tag::Double).into()),
        ),
        ("Motion", motion),
        (
            "Rotation",
            Tag::List(TagType::Float, entity.rotation.map(Tag::Float).into()),
        ),
        ("Air", Tag::Short(300)),
        ("Fire", fire),
        ("Invulnerable", Tag::Byte(0)),
        ("OnGround", ground),
        ("PortalCooldown", Tag::Int(0)),
        ("fall_distance", Tag::Double(0.0)),
    ] {
        if fields.insert(key.into(), value).is_some() {
            return Err(invalid("payload overrides a base field"));
        }
    }
    Ok(Tag::Compound(fields))
}
