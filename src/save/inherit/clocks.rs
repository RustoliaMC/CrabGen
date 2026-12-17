//! `WorldGenRegion` uses Overworld clock ticks, zero inhabited time and
//! dimension-specific moon brightness for newly generated residents.

use super::{Dimension, Error, fields::Fields};
use crate::save::fresh::Difficulty;
use crabgen_nbt::Tag;

pub(super) fn time(data: Fields<'_>) -> Result<i64, Error> {
    const OVERWORLD: &str = "minecraft:overworld";
    data.only(&[OVERWORLD, "minecraft:the_end"])?;
    let mut ticks = 0;
    for id in data.fields.keys() {
        let clock = data.child(id)?;
        clock.only(&["total_ticks", "partial_tick", "rate", "paused"])?;
        for key in ["partial_tick", "rate"] {
            if let Some(tag) = clock.fields.get(key)
                && !matches!(tag, Tag::Float(value) if value.is_finite())
            {
                return Err(clock.invalid(key, "Expected a finite float"));
            }
        }
        if clock.fields.contains_key("paused") {
            clock.flag("paused")?;
        }
        let total = clock.long("total_ticks")?;
        if id == OVERWORLD {
            ticks = total;
        }
    }
    Ok(ticks)
}

fn moon(dimension: Dimension, ticks: i64) -> f32 {
    // The Nether and End do not install the moon timeline. Their default
    // visual/moon_phase attribute is a full moon.
    if dimension != Dimension::Overworld {
        return 1.0;
    }
    match ticks.rem_euclid(192_000) / 24_000 {
        0 => 1.0,
        1 | 7 => 0.75,
        2 | 6 => 0.5,
        3 | 5 => 0.25,
        _ => 0.0,
    }
}

pub(super) fn multiplier(difficulty: Difficulty, dimension: Dimension, ticks: i64) -> f32 {
    let base = match difficulty {
        Difficulty::Peaceful | Difficulty::Easy => return 0.0,
        Difficulty::Normal => 2.0,
        Difficulty::Hard => 3.0,
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "The saturated time interval fits in 24 bits and converts exactly to binary32"
    )]
    let elapsed = ticks.clamp(72_000, 1_512_000) as f32 - 72_000.0;
    let age = elapsed / 1_440_000.0 * 0.25;
    let lunar = (moon(dimension, ticks) * 0.25).min(age);
    let effective = (0.75 + age + lunar) * base;
    ((effective - 2.0) / 2.0).clamp(0.0, 1.0)
}
