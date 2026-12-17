//! Resolve a pinned structure-set registry once, before chunk work.

use super::{Error, Exclusion, Grid, Placements, RandomSpread, Reducer, Rings, Spread};
use crabgen_data::DataPack;
use serde_json::Value;
use std::{collections::BTreeSet, ops::RangeInclusive};

impl Placements {
    /// Load the structure sets applicable to the normal Overworld.
    ///
    /// The 26.4 `is_overworld` tag lists exactly the 57 biomes in the normal
    /// Overworld climate report. Comparing tags here requires no optional
    /// reports. It does not test the local biome at any individual chunk.
    ///
    /// # Errors
    ///
    /// Returns an error for missing data or unsupported placement parameters.
    pub fn overworld(data: &DataPack) -> Result<Self, Error> {
        let possible = biomes(data, "#minecraft:is_overworld")?;
        let mut spread = Vec::new();
        let mut strongholds = None;
        for file in data.paths() {
            let Some(key) = file
                .strip_prefix("data/minecraft/worldgen/structure_set/")
                .and_then(|name| name.strip_suffix(".json"))
            else {
                continue;
            };
            let set = data.json(file)?;
            if !applicable(data, &set, &possible)? {
                continue;
            }
            let placement = &set["placement"];
            match text(placement, "type")? {
                "minecraft:random_spread" => {
                    spread.push(RandomSpread::load(
                        data,
                        &format!("minecraft:{key}"),
                        placement,
                    )?);
                }
                "minecraft:concentric_rings" if key == "strongholds" => {
                    strongholds = Some(Rings {
                        count: integer(placement, "count", 1..=4095)?,
                        distance: integer(placement, "distance", 0..=1023)?,
                        spread: integer(placement, "spread", 0..=1023)?,
                        preferred_biomes: biomes(data, text(placement, "preferred_biomes")?)?,
                    });
                }
                _ => return Err(Error::Field("type")),
            }
        }
        Ok(Self {
            spread,
            strongholds: strongholds.ok_or(Error::Field("strongholds"))?,
        })
    }
}

impl RandomSpread {
    pub(crate) fn load(data: &DataPack, id: &str, placement: &Value) -> Result<Self, Error> {
        if text(placement, "type")? != "minecraft:random_spread" {
            return Err(Error::Field("type"));
        }
        let exclusion = placement
            .get("exclusion_zone")
            .map(|zone| exclusion(data, zone))
            .transpose()?;
        Ok(Self {
            id: id.into(),
            grid: grid(placement)?,
            reducer: reducer(placement)?,
            exclusion,
        })
    }
}

fn text<'a>(value: &'a Value, key: &'static str) -> Result<&'a str, Error> {
    value[key].as_str().ok_or(Error::Field(key))
}

fn integer(value: &Value, key: &'static str, limits: RangeInclusive<i32>) -> Result<i32, Error> {
    value[key]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| limits.contains(n))
        .ok_or(Error::Field(key))
}

fn applicable(data: &DataPack, set: &Value, possible: &BTreeSet<String>) -> Result<bool, Error> {
    let entries = set["structures"]
        .as_array()
        .ok_or(Error::Field("structures"))?;
    for entry in entries {
        let structure = data.worldgen("structure", text(entry, "structure")?)?;
        if !biomes(data, text(&structure, "biomes")?)?.is_disjoint(possible) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn biomes(data: &DataPack, root: &str) -> Result<BTreeSet<String>, Error> {
    let mut pending = vec![root.to_owned()];
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    while let Some(entry) = pending.pop() {
        if let Some(tag) = entry.strip_prefix("#minecraft:") {
            if !seen.insert(tag.to_owned()) {
                continue;
            }
            let path = format!("data/minecraft/tags/worldgen/biome/{tag}.json");
            let members = data.json(&path)?;
            let values = members["values"].as_array().ok_or(Error::Field("values"))?;
            for value in values {
                pending.push(value.as_str().ok_or(Error::Field("biomes"))?.to_owned());
            }
        } else if entry.starts_with("minecraft:") {
            names.insert(entry);
        } else {
            return Err(Error::Field("biomes"));
        }
    }
    Ok(names)
}

fn grid(placement: &Value) -> Result<Grid, Error> {
    let spacing = integer(placement, "spacing", 1..=4096)?;
    let spread = match placement.get("spread_type").map(Value::as_str) {
        None | Some(Some("linear")) => Spread::Linear,
        Some(Some("triangular")) => Spread::Triangular,
        _ => return Err(Error::Field("spread_type")),
    };
    let separation = integer(placement, "separation", 0..=spacing - 1)?;
    let salt = integer(placement, "salt", 0..=i32::MAX)?;
    Ok(Grid::new(spacing, separation, salt, spread)?)
}

fn exclusion(data: &DataPack, zone: &Value) -> Result<Exclusion, Error> {
    let target = data.worldgen("structure_set", text(zone, "other_set")?)?;
    let placement = &target["placement"];
    // The Overworld's only exclusion targets villages. Direct grid lookup is
    // valid only for an unconditional target without another exclusion.
    if text(placement, "type")? != "minecraft:random_spread"
        || !matches!(reducer(placement)?, Reducer::Always)
        || placement.get("exclusion_zone").is_some()
    {
        return Err(Error::Field("other_set"));
    }
    Ok(Exclusion {
        grid: grid(placement)?,
        radius: integer(zone, "chunk_count", 1..=16)?,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "The game reads frequency as a float and truncates its reciprocal for outposts"
)]
fn reducer(placement: &Value) -> Result<Reducer, Error> {
    let Some(value) = placement.get("frequency") else {
        return Ok(Reducer::Always);
    };
    let frequency = value
        .as_f64()
        .filter(|n| (0.0..=1.0).contains(n))
        .ok_or(Error::Field("frequency"))? as f32;
    if frequency >= 1.0 {
        return Ok(Reducer::Always);
    }
    match text(placement, "frequency_reduction_method")? {
        "legacy_type_1" => Ok(Reducer::Outposts(frequency.recip() as i32)),
        "legacy_type_2" => Ok(Reducer::Treasure(frequency)),
        "legacy_type_3" => Ok(Reducer::Mineshafts(frequency)),
        _ => Err(Error::Field("frequency_reduction_method")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn malformed_grids_are_rejected_before_drawing() {
        for (spacing, separation) in [(0, 0), (4, 4), (4, -1), (4097, 0)] {
            let value = json!({"salt": 1, "spacing": spacing, "separation": separation});
            assert!(grid(&value).is_err());
        }
        let unknown = json!({"salt":1, "spacing":4, "separation":1, "spread_type":"unknown"});
        assert!(matches!(grid(&unknown), Err(Error::Field("spread_type"))));
    }

    #[test]
    fn unsupported_frequency_settings_do_not_default_to_always() {
        assert!(reducer(&json!({"frequency": 2.0})).is_err());
        assert!(
            reducer(&json!({"frequency": 0.5, "frequency_reduction_method": "unknown"})).is_err()
        );
    }
}
