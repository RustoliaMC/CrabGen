//! Layer lengths draw before any placement checks. State draws occur only
//! for surviving layers, with berry selection preceding tip age.

use super::{BlockRegistry, DataPack, Error, Random, RandomSource, StateId};
use crate::feature_values::{Weighted, replace, state};
use serde_json::Value;

fn bound(v: &Value) -> Result<i32, Error> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (0..=32).contains(n))
        .ok_or(Error::Field("column bound"))
}

fn range(v: &Value) -> Result<(i32, i32), Error> {
    let min = bound(&v["min_inclusive"])?;
    let max = bound(&v["max_inclusive"])?;
    if min > max {
        return Err(Error::Field("column interval"));
    }
    Ok((min, max - min + 1))
}

#[derive(Debug)]
pub(super) enum Height {
    Fixed(i32),
    Range { min: i32, bound: i32, biased: bool },
    Weighted(Weighted<Self>),
}

impl Height {
    pub(super) fn parse(raw: &Value) -> Result<Self, Error> {
        Self::layer(raw, true)
    }

    fn layer(raw: &Value, allow_choice: bool) -> Result<Self, Error> {
        match raw["type"].as_str() {
            None if raw.is_number() => Ok(Self::Fixed(bound(raw)?)),
            Some("minecraft:uniform" | "minecraft:biased_to_bottom") => {
                let (min, bound) = range(raw)?;
                Ok(Self::Range {
                    min,
                    bound,
                    biased: raw["type"] == "minecraft:biased_to_bottom",
                })
            }
            Some("minecraft:weighted_list") if allow_choice => {
                let entries = Weighted::parse(&raw["distribution"], Error::Field, |v| {
                    Self::layer(v, false)
                })?;
                Ok(Self::Weighted(entries))
            }
            _ => Err(Error::Field("column height")),
        }
    }

    pub(super) fn sample(&self, random: &mut Random) -> Result<i32, Error> {
        match self {
            Self::Fixed(n) => Ok(*n),
            Self::Range { min, bound, biased } => {
                let n = if *biased {
                    random.next_int_bound(*bound)? + 1
                } else {
                    *bound
                };
                Ok(*min + random.next_int_bound(n)?)
            }
            Self::Weighted(entries) => entries.sample(random)?.sample(random),
        }
    }
}

#[derive(Debug)]
pub(super) struct Provider {
    source: Source,
    age_count: Option<i32>,
}

#[derive(Debug)]
enum Source {
    Fixed(Vec<StateId>),
    Weighted(Weighted<Vec<StateId>>),
}

fn palette(
    blocks: &BlockRegistry,
    raw: &Value,
    age: Option<(i32, i32)>,
) -> Result<Vec<StateId>, Error> {
    let id = state(blocks, raw)?;
    let Some((low, width)) = age else {
        return Ok(vec![id]);
    };
    (low..low + width)
        .map(|age| Ok(replace(blocks, id, "age", &age.to_string())?))
        .collect()
}

impl Provider {
    pub(super) fn parse(
        data: &DataPack,
        blocks: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        if let Some(id) = raw.as_str() {
            let definition = data.worldgen("block_state_provider", id)?;
            return Self::inline(blocks, &definition);
        }
        Self::inline(blocks, raw)
    }

    pub(super) fn inline(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let (source, age) = if raw["type"] == "minecraft:randomized_int" {
            if raw["property"] != "age" || raw["values"]["type"] != "minecraft:uniform" {
                return Err(Error::Field("randomized age"));
            }
            (&raw["source"], Some(range(&raw["values"])?))
        } else {
            (raw, None)
        };
        let source = match source["type"].as_str() {
            Some("minecraft:weighted") => {
                let list = Weighted::parse(&source["entries"], Error::Field, |entry| {
                    palette(blocks, entry, age)
                })?;
                Source::Weighted(list)
            }
            None if source.get("type").is_none() => Source::Fixed(palette(blocks, source, age)?),
            _ => return Err(Error::Field("column state provider")),
        };
        Ok(Self {
            source,
            age_count: age.map(|(_, width)| width),
        })
    }

    pub(super) fn sample(&self, random: &mut Random) -> Result<StateId, Error> {
        let states = match &self.source {
            Source::Fixed(states) => states,
            Source::Weighted(list) => list.sample(random)?,
        };
        let index = if let Some(width) = self.age_count {
            random.next_int_bound(width)?.cast_unsigned() as usize
        } else {
            0
        };
        states
            .get(index)
            .copied()
            .ok_or(Error::Field("column states"))
    }
}
