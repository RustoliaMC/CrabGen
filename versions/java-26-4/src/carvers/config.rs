//! The three providers used by the verified default Overworld profile.

use super::Error;
use crabgen_data::DataPack;
use crabgen_worldgen::random::RandomSource;
use serde_json::Value;

#[derive(Debug)]
pub(super) struct Entry {
    pub probability: f32,
    pub min_y: i32,
    pub max_y: i32,
    pub shape: Shape,
}

#[derive(Debug)]
pub(super) enum Shape {
    Cave(Cave),
    Canyon(Canyon),
}

#[derive(Debug)]
pub(super) struct Cave {
    pub count_min: i32,
    pub count_max: i32,
    pub thickness: Trapezoid,
    pub bias: bool,
    pub room: Uniform,
    pub horizontal: Uniform,
    pub vertical: Uniform,
    pub start: f32,
    pub floor: Uniform,
}

#[derive(Debug)]
pub(super) struct Canyon {
    pub pitch: Uniform,
    pub scale: f32,
    pub thickness: Trapezoid,
    pub distance: Uniform,
    pub smoothness: i32,
    pub horizontal: Uniform,
    pub default_factor: f32,
    pub center_factor: f32,
}

pub(super) fn load(data: &DataPack) -> Result<[Entry; 3], Error> {
    let biome = data.worldgen("biome", "minecraft:plains")?;
    let names = biome["carvers"]
        .as_array()
        .ok_or(Error::Parameter("carvers"))?;
    let [first, second, third] = names.as_slice() else {
        return Err(Error::Parameter("carvers"));
    };
    let entry = |name: &Value| {
        let id = name.as_str().ok_or(Error::Parameter("carver name"))?;
        parse(&data.worldgen("carver", id)?)
    };
    Ok([entry(first)?, entry(second)?, entry(third)?])
}

pub(super) fn parse(v: &Value) -> Result<Entry, Error> {
    let probability = number(v, "probability")?;
    if !(0.0..=1.0).contains(&probability) {
        return Err(Error::Parameter("probability"));
    }
    let height = &v["y"];
    require(height, "minecraft:uniform")?;
    let min_y = anchor(&height["min_inclusive"])?;
    let max_y = anchor(&height["max_inclusive"])?;
    if min_y < -64 || min_y > max_y || max_y > 319 {
        return Err(Error::Parameter("y"));
    }
    let shape = match v["type"].as_str() {
        Some("minecraft:cave") => {
            let count = &v["count"];
            require(count, "minecraft:very_biased_to_bottom")?;
            let count_min = integer(count, "min_inclusive")?;
            let count_max = integer(count, "max_inclusive")?;
            if count_min < 0 || count_min > count_max || count_max > 14 {
                return Err(Error::Parameter("count"));
            }
            Shape::Cave(Cave {
                count_min,
                count_max,
                thickness: Trapezoid::read(&v["thickness"])?,
                bias: v["weird_thickness_bias"]
                    .as_bool()
                    .ok_or(Error::Parameter("weird_thickness_bias"))?,
                room: Uniform::read(&v["room_vertical_radius_multiplier"])?,
                horizontal: Uniform::read(&v["horizontal_radius_multiplier"])?,
                vertical: Uniform::read(&v["vertical_radius_multiplier"])?,
                start: if v.get("start_vertical_radius_multiplier").is_some() {
                    number(v, "start_vertical_radius_multiplier")?
                } else {
                    1.0
                },
                floor: Uniform::read(&v["floor_level"])?,
            })
        }
        Some("minecraft:canyon") => {
            let shape = &v["shape"];
            let smoothness = integer(shape, "width_smoothness")?;
            if smoothness < 1 {
                return Err(Error::Parameter("width_smoothness"));
            }
            Shape::Canyon(Canyon {
                pitch: Uniform::read(&v["vertical_rotation"])?,
                scale: number(shape, "y_scale")?,
                thickness: Trapezoid::read(&shape["thickness"])?,
                distance: Uniform::read(&shape["distance_factor"])?,
                smoothness,
                horizontal: Uniform::read(&shape["horizontal_radius_factor"])?,
                default_factor: number(shape, "vertical_radius_default_factor")?,
                center_factor: number(shape, "vertical_radius_center_factor")?,
            })
        }
        _ => return Err(Error::Parameter("type")),
    };
    Ok(Entry {
        probability,
        min_y,
        max_y,
        shape,
    })
}

fn require(v: &Value, name: &'static str) -> Result<(), Error> {
    if v["type"] != name {
        return Err(Error::Parameter(name));
    }
    Ok(())
}

fn anchor(v: &Value) -> Result<i32, Error> {
    if v.get("absolute").is_some() {
        integer(v, "absolute")
    } else {
        integer(v, "above_bottom")?
            .checked_sub(64)
            .ok_or(Error::Parameter("above_bottom"))
    }
}

fn integer(v: &Value, field: &'static str) -> Result<i32, Error> {
    v[field]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(Error::Parameter(field))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the vanilla providers decode binary32 values"
)]
fn number(v: &Value, field: &'static str) -> Result<f32, Error> {
    let value = v[field].as_f64().ok_or(Error::Parameter(field))? as f32;
    if !value.is_finite() {
        return Err(Error::Parameter(field));
    }
    Ok(value)
}

#[derive(Debug)]
pub(super) struct Uniform {
    low: f32,
    high: f32,
}

impl Uniform {
    fn read(v: &Value) -> Result<Self, Error> {
        require(v, "minecraft:uniform")?;
        let low = number(v, "min_inclusive")?;
        let high = number(v, "max_exclusive")?;
        if low >= high {
            return Err(Error::Parameter("uniform range"));
        }
        Ok(Self { low, high })
    }

    pub(super) fn sample(&self, rng: &mut impl RandomSource) -> f32 {
        rng.next_float() * (self.high - self.low) + self.low
    }
}

#[derive(Debug)]
pub(super) struct Trapezoid {
    min: f32,
    broad: f32,
    narrow: f32,
}

impl Trapezoid {
    fn read(v: &Value) -> Result<Self, Error> {
        require(v, "minecraft:trapezoid")?;
        let min = number(v, "min")?;
        let span = number(v, "max")? - min;
        let plateau = number(v, "plateau")?;
        if !(0.0..=span).contains(&plateau) {
            return Err(Error::Parameter("plateau"));
        }
        let narrow = (span - plateau) * 0.5;
        Ok(Self {
            min,
            broad: span - narrow,
            narrow,
        })
    }

    pub(super) fn sample(&self, rng: &mut impl RandomSource) -> f32 {
        self.min + rng.next_float() * self.broad + rng.next_float() * self.narrow
    }
}
