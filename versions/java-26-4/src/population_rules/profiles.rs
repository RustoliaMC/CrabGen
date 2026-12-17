//! Additional stock Overworld spawn profiles and group inheritance.

use super::{Appearance, population};
use crabgen_worldgen::random::RandomSource;

/// A horse's inherited or selected color and independently drawn attributes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Horse {
    /// Color in the low byte and markings in the high byte.
    pub variant: i32,
    /// Maximum health in hit points.
    pub health: u8,
    /// Base movement speed.
    pub speed: f64,
    /// Base jump strength.
    pub jump: f64,
}

impl Horse {
    pub(crate) fn draw(
        region: &mut impl RandomSource,
        previous: Option<Appearance>,
    ) -> Result<Self, population::Error> {
        let color = match previous {
            Some(Appearance::Horse(horse)) => horse.variant & 255,
            None => region.next_int_bound(7)?,
            _ => return Err(population::Error::Field("horse group")),
        };
        let variant = color | (region.next_int_bound(5)? << 8);
        let health = health(region)?;
        let speed = (f64::from(0.45_f32)
            + region.next_double() * 0.3
            + region.next_double() * 0.3
            + region.next_double() * 0.3)
            * 0.25;
        let jump = f64::from(0.4_f32)
            + region.next_double() * 0.2
            + region.next_double() * 0.2
            + region.next_double() * 0.2;
        Ok(Self {
            variant,
            health,
            speed,
            jump,
        })
    }
}

pub(super) fn health(region: &mut impl RandomSource) -> Result<u8, population::Error> {
    u8::try_from(15 + region.next_int_bound(8)? + region.next_int_bound(9)?)
        .map_err(|_| population::Error::Field("max_health"))
}

pub(super) fn llama(
    region: &mut impl RandomSource,
    previous: Option<Appearance>,
) -> Result<Appearance, population::Error> {
    let max_strength = if region.next_float() < 0.04 { 5 } else { 3 };
    let strength = 1 + region.next_int_bound(max_strength)?;
    let variant = match previous {
        Some(Appearance::Llama { variant, .. }) => variant,
        None => region.next_int_bound(4)?,
        _ => return Err(population::Error::Field("llama group")),
    };
    Ok(Appearance::Llama {
        variant,
        strength,
        health: health(region)?,
    })
}

/// Side of the single missing horn on a goat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horn {
    /// Left horn.
    Left,
    /// Right horn.
    Right,
}

pub(super) fn goat(region: &mut impl RandomSource) -> Result<Appearance, population::Error> {
    // Cooldowns are initialized before deciding whether this goat screams.
    let jump = 600 + region.next_int_bound(601)?;
    let ram = 600 + region.next_int_bound(5401)?;
    let screaming = region.next_double() < 0.02;
    let missing = (region.next_float() < 0.1).then(|| {
        if region.next_bool() {
            Horn::Left
        } else {
            Horn::Right
        }
    });
    Ok(Appearance::Goat {
        jump,
        ram,
        screaming,
        missing,
    })
}

/// A panda's main or hidden gene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gene {
    /// Common baseline.
    Normal,
    /// Reduced movement speed.
    Lazy,
    /// Worried temperament.
    Worried,
    /// Playful temperament.
    Playful,
    /// Aggressive temperament.
    Aggressive,
    /// Recessive reduced health.
    Weak,
    /// Recessive brown coat.
    Brown,
}

impl Gene {
    pub(super) fn draw(region: &mut impl RandomSource) -> Result<Self, population::Error> {
        Ok(match region.next_int_bound(16)? {
            0 => Self::Lazy,
            1 => Self::Worried,
            2 => Self::Playful,
            4 => Self::Aggressive,
            3 | 5..=8 => Self::Weak,
            9..=10 => Self::Brown,
            _ => Self::Normal,
        })
    }

    /// The serialized vanilla gene name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Lazy => "lazy",
            Self::Worried => "worried",
            Self::Playful => "playful",
            Self::Aggressive => "aggressive",
            Self::Weak => "weak",
            Self::Brown => "brown",
        }
    }
}
