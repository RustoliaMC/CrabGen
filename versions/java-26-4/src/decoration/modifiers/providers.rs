//! Value and height providers used by supported placement chains.

use super::{Error, Random, RandomSource, Value};
use crate::extensions::Temperature;

#[derive(Debug)]
pub(super) enum NoiseCount {
    Scaled {
        factor: f64,
        offset: f64,
        ratio: i32,
    },
    Threshold {
        level: f64,
        below: i32,
        above: i32,
    },
}

impl NoiseCount {
    pub(super) fn parse(value: &Value) -> Result<Self, Error> {
        let float = |name: &str| {
            value[name]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or(Error::Field("noise count parameter"))
        };
        let count = |name: &str| {
            let n = integer(&value[name])?;
            if (0..=256).contains(&n) {
                Ok(n)
            } else {
                Err(Error::Field("noise count"))
            }
        };
        if value["type"] == "minecraft:noise_threshold_count" {
            return Ok(Self::Threshold {
                level: float("noise_level")?,
                below: count("below_noise")?,
                above: count("above_noise")?,
            });
        }
        let factor = float("noise_factor")?;
        let offset = if value.get("noise_offset").is_some() {
            float("noise_offset")?
        } else {
            0.0
        };
        if factor < 1.0 || offset.abs() > 1.0 {
            return Err(Error::Field("noise factor or offset"));
        }
        Ok(Self::Scaled {
            factor,
            offset,
            ratio: count("noise_to_count_ratio")?,
        })
    }

    pub(super) fn limit(&self) -> i32 {
        match *self {
            Self::Scaled { .. } => 512,
            Self::Threshold { above, below, .. } => above.max(below),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java converts the rounded count to int"
    )]
    pub(super) fn sample(&self, source: &Temperature, x: i32, z: i32) -> Result<i32, Error> {
        let field =
            |factor| f64::from(source.biome_info(f64::from(x) / factor, f64::from(z) / factor));
        let count = match *self {
            Self::Scaled {
                factor,
                offset,
                ratio,
            } => ((field(factor) + offset) * f64::from(ratio)).ceil() as i32,
            Self::Threshold {
                level,
                below,
                above,
            } => {
                if field(200.0) < level {
                    below
                } else {
                    above
                }
            }
        };
        if count > self.limit() {
            return Err(Error::Field("noise count limit"));
        }
        Ok(count.max(0))
    }
}

pub(super) fn integer(value: &Value) -> Result<i32, Error> {
    value
        .as_i64()
        .and_then(|x| i32::try_from(x).ok())
        .ok_or(Error::Field("modifier integer"))
}

fn small(value: &Value) -> Result<i32, Error> {
    let n = integer(value)?;
    if !(-4096..=4096).contains(&n) {
        return Err(Error::Field("provider bound"));
    }
    Ok(n)
}

fn bounds(value: &Value) -> Result<(i32, i32), Error> {
    let low = small(&value["min_inclusive"])?;
    let high = small(&value["max_inclusive"])?;
    if low > high {
        return Err(Error::Field("provider range"));
    }
    Ok((low, high))
}

fn draw(random: &mut Random, low: i32, high: i32) -> Result<i32, Error> {
    Ok(low + random.next_int_bound(high - low + 1)?)
}

#[derive(Debug)]
pub(super) enum Count {
    Constant(i32),
    Biased(i32, i32),
    Uniform(i32, i32),
    Clamped {
        source: (i32, i32),
        min: i32,
        max: i32,
    },
    Weighted {
        first: i32,
        second: i32,
        split: i32,
        total: i32,
    },
}

impl Count {
    pub(super) fn parse(value: &Value) -> Result<Self, Error> {
        let count = if value.is_number() {
            Self::Constant(small(value)?)
        } else {
            match value["type"].as_str() {
                Some("minecraft:uniform") => {
                    let (low, high) = bounds(value)?;
                    Self::Uniform(low, high)
                }
                Some("minecraft:clamped") if value["source"]["type"] == "minecraft:uniform" => {
                    let source = bounds(&value["source"])?;
                    let (min, max) = bounds(value)?;
                    Self::Clamped { source, min, max }
                }
                Some("minecraft:weighted_list") => {
                    let Some([a, b]) = value["distribution"].as_array().map(Vec::as_slice) else {
                        return Err(Error::Field("count distribution"));
                    };
                    let split = small(&a["weight"])?;
                    let other = small(&b["weight"])?;
                    if split <= 0 || other <= 0 {
                        return Err(Error::Field("count weight"));
                    }
                    Self::Weighted {
                        first: small(&a["data"])?,
                        second: small(&b["data"])?,
                        split,
                        total: split + other,
                    }
                }
                _ => return Err(Error::Field("count type")),
            }
        };
        if count.range().0 < 0 || count.max() > 256 {
            return Err(Error::Field("count bounds"));
        }
        Ok(count)
    }

    pub(super) fn nether(value: &Value) -> Result<Self, Error> {
        if value["type"] != "minecraft:biased_to_bottom" {
            return Self::parse(value);
        }
        let (low, high) = bounds(value)?;
        if low < 0 || high > 256 {
            return Err(Error::Field("biased count"));
        }
        Ok(Self::Biased(low, high))
    }

    fn range(&self) -> (i32, i32) {
        match *self {
            Self::Constant(n) => (n, n),
            Self::Uniform(low, high)
            | Self::Biased(low, high)
            | Self::Clamped {
                min: low,
                max: high,
                ..
            } => (low, high),
            Self::Weighted { first, second, .. } => (first.min(second), first.max(second)),
        }
    }

    pub(super) fn max(&self) -> i32 {
        self.range().1
    }

    pub(super) fn sample(&self, random: &mut Random) -> Result<i32, Error> {
        match *self {
            Self::Constant(n) => Ok(n),
            Self::Biased(low, high) => {
                let limit = draw(random, low, high)?;
                draw(random, low, limit)
            }
            Self::Uniform(low, high) => draw(random, low, high),
            Self::Clamped {
                source: (low, high),
                min,
                max,
            } => Ok(draw(random, low, high)?.clamp(min, max)),
            Self::Weighted {
                first,
                second,
                split,
                total,
            } => Ok(if random.next_int_bound(total)? < split {
                first
            } else {
                second
            }),
        }
    }
}

#[derive(Debug)]
pub(super) enum Height {
    Uniform(i32, i32),
    Trapezoid(i32, i32, i32),
    VeryBiased(i32, i32, i32),
}

fn anchor(value: &Value, [bottom, top]: [i32; 2]) -> Result<i32, Error> {
    match (
        value.get("absolute"),
        value.get("above_bottom"),
        value.get("below_top"),
    ) {
        (Some(n), None, None) => small(n),
        (None, Some(n), None) => Ok(bottom + small(n)?),
        (None, None, Some(n)) => Ok(top - small(n)?),
        _ => Err(Error::Field("height anchor")),
    }
}

impl Height {
    pub(super) fn parse(value: &Value) -> Result<Self, Error> {
        Self::parse_in(value, [-64, 319])
    }

    pub(super) fn parse_in(value: &Value, bounds: [i32; 2]) -> Result<Self, Error> {
        let low = anchor(&value["min_inclusive"], bounds)?;
        let high = anchor(&value["max_inclusive"], bounds)?;
        if high < low {
            return Err(Error::Field("height bounds"));
        }
        match value["type"].as_str() {
            Some("minecraft:uniform") => Ok(Self::Uniform(low, high)),
            Some("minecraft:trapezoid") => {
                let plateau = value.get("plateau").map_or(Ok(0), small)?;
                if plateau < 0 {
                    return Err(Error::Field("height plateau"));
                }
                Ok(Self::Trapezoid(low, high, plateau))
            }
            Some("minecraft:very_biased_to_bottom") => {
                let inner = small(&value["inner"])?;
                if !(1..=high - low).contains(&inner) {
                    return Err(Error::Field("height inner"));
                }
                Ok(Self::VeryBiased(low, high, inner))
            }
            _ => Err(Error::Field("height type")),
        }
    }

    pub(super) fn sample(&self, random: &mut Random) -> Result<i32, Error> {
        match *self {
            Self::Uniform(low, high) => draw(random, low, high),
            Self::Trapezoid(low, high, plateau) => {
                let width = high - low;
                if plateau >= width {
                    return draw(random, low, high);
                }
                let side = (width - plateau) / 2;
                Ok(low + draw(random, 0, width - side)? + draw(random, 0, side)?)
            }
            Self::VeryBiased(low, high, inner) => {
                // This provider uses Mth.nextInt, which unlike uniform
                // providers skips the draw on a singleton range.
                let mut inclusive = |a, b| if a >= b { Ok(a) } else { draw(random, a, b) };
                let first = inclusive(low + inner, high)?;
                let second = inclusive(low, first - 1)?;
                inclusive(low, second - 1 + inner)
            }
        }
    }
}

#[derive(Debug)]
pub(super) enum Offset {
    Constant(i32),
    Uniform(i32, i32),
    Trapezoid(i32),
    Normal {
        mean: f32,
        deviation: f32,
        low: i32,
        high: i32,
    },
}

impl Offset {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java provider fields are floats"
    )]
    pub(super) fn parse(value: &Value) -> Result<Self, Error> {
        if value.is_number() {
            return Ok(Self::Constant(small(value)?));
        }
        match value["type"].as_str() {
            Some("minecraft:uniform") => {
                let (low, high) = bounds(value)?;
                Ok(Self::Uniform(low, high))
            }
            Some("minecraft:trapezoid") => {
                let extent = small(&value["max"])?;
                if extent < 0 || small(&value["min"])? != -extent || small(&value["plateau"])? != 0
                {
                    return Err(Error::Field("offset trapezoid"));
                }
                Ok(Self::Trapezoid(extent))
            }
            Some("minecraft:clamped_normal") => {
                let (low, high) = bounds(value)?;
                let float = |name: &str| {
                    value[name]
                        .as_f64()
                        .map(|v| v as f32)
                        .filter(|v| v.is_finite())
                        .ok_or(Error::Field("offset float"))
                };
                Ok(Self::Normal {
                    mean: float("mean")?,
                    deviation: float("deviation")?,
                    low,
                    high,
                })
            }
            _ => Err(Error::Field("offset type")),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java narrows to float before scaling, then truncates to int"
    )]
    pub(super) fn sample(&self, random: &mut Random) -> Result<i32, Error> {
        match *self {
            Self::Constant(n) => Ok(n),
            Self::Uniform(low, high) => draw(random, low, high),
            Self::Trapezoid(n) => Ok(draw(random, 0, n)? - draw(random, 0, n)?),
            Self::Normal {
                mean,
                deviation,
                low,
                high,
            } => {
                let value = mean + random.next_gaussian() as f32 * deviation;
                Ok((value as i32).clamp(low, high))
            }
        }
    }
}
