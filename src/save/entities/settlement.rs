//! Entity records for structure pool placements.

use super::{Compound, Entity, Error, Tag, TagType};

/// Registry key for the hanging cushions in abandoned camps.
pub const CUSHION: &str = "minecraft:cushion";

const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

impl Entity<'static> {
    /// Load a transformed abandoned camp cushion from a pool placement.
    /// Supply the effect NBT with `UUID` removed and the new world identity.
    ///
    /// # Errors
    ///
    /// Rejects unexpected cushion data and inconsistent anchors.
    pub fn cushion(mut nbt: Compound, uuid: [i32; 4]) -> Result<Self, Error> {
        for (key, value) in [
            ("id", Tag::String(CUSHION.into())),
            (
                "Motion",
                Tag::List(TagType::Double, vec![Tag::Double(0.0); 3]),
            ),
            ("Air", Tag::Short(300)),
            ("Fire", Tag::Short(0)),
            ("Invulnerable", Tag::Byte(0)),
            ("OnGround", Tag::Byte(0)),
            ("PortalCooldown", Tag::Int(0)),
            ("fall_distance", Tag::Double(0.0)),
        ] {
            if nbt.remove(key) != Some(value) {
                return Err(Error::Template(key));
            }
        }
        let (position, rotation) = placement(&mut nbt)?;
        let Some(Tag::IntArray(at)) = nbt.get("block_pos") else {
            return Err(Error::Template("block_pos"));
        };
        if at.len() != 3
            || !position
                .into_iter()
                .zip(at)
                .all(|(p, &b)| (f64::from(b)..f64::from(b) + 1.0).contains(&p))
        {
            return Err(Error::Template("block_pos"));
        }
        if !nbt
            .get("color")
            .and_then(Tag::as_str)
            .is_some_and(|color| COLORS.contains(&color))
        {
            return Err(Error::Template("color"));
        }
        if nbt.len() != 2 {
            return Err(Error::Template("unexpected cushion field"));
        }
        Ok(Self {
            id: CUSHION,
            uuid,
            position,
            rotation,
            fields: nbt,
        })
    }
}

pub(super) fn placement(nbt: &mut Compound) -> Result<([f64; 3], [f32; 2]), Error> {
    let Some(Tag::List(TagType::Double, pos)) = nbt.remove("Pos") else {
        return Err(Error::Template("Pos"));
    };
    let [Tag::Double(x), Tag::Double(y), Tag::Double(z)] = pos.as_slice() else {
        return Err(Error::Template("Pos"));
    };
    let Some(Tag::List(TagType::Float, angles)) = nbt.remove("Rotation") else {
        return Err(Error::Template("Rotation"));
    };
    let [Tag::Float(yaw), Tag::Float(pitch)] = angles.as_slice() else {
        return Err(Error::Template("Rotation"));
    };
    if ![x, y, z].iter().all(|v| v.is_finite())
        || !yaw.is_finite()
        || !(-90.0..=90.0).contains(pitch)
    {
        return Err(Error::Template("placement"));
    }
    // First load keeps the sign of nonzero yaw, including angles over 180°.
    let normalized = yaw % 360.0;
    Ok((
        [*x, *y, *z],
        [if normalized == 0.0 { 0.0 } else { normalized }, *pitch],
    ))
}
