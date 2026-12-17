//! Providers are resolved to target states before any terrain reads.

mod flowers;

use super::{BlockRegistry, DataPack, Error, Pos, Random, RandomSource, StateId, Target, state_id};
use flowers::Flowers;
use serde_json::Value;

#[derive(Debug)]
pub(super) enum Provider {
    Constant(Target),
    Uniform(Vec<Target>),
    Weighted(Vec<(i32, Target)>, i32),
    Flowers(Box<Flowers>),
}

fn state(blocks: &BlockRegistry, raw: &Value) -> Result<Target, Error> {
    let name = raw
        .as_str()
        .or_else(|| raw["id"].as_str())
        .ok_or(Error::Field("state"))?;
    let id = if let Some(props) = raw.get("properties") {
        let pairs = props
            .as_object()
            .ok_or(Error::Field("properties"))?
            .iter()
            .map(|(k, v)| Ok((k, v.as_str().ok_or(Error::Field("property value"))?)))
            .collect::<Result<Vec<_>, Error>>()?;
        blocks.state_id(name, pairs)?
    } else {
        state_id(blocks, name)?
    };
    Target::resolve(blocks, id)
}

fn weighted(blocks: &BlockRegistry, raw: &Value) -> Result<Provider, Error> {
    let entries = raw["entries"]
        .as_array()
        .filter(|v| (1..=32).contains(&v.len()))
        .ok_or(Error::Field("weighted list"))?;
    let mut total = 0_i32;
    let mut targets = Vec::with_capacity(entries.len());
    for item in entries {
        let weight = item["weight"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or(Error::Field("weight"))?;
        total = total
            .checked_add(weight)
            .ok_or(Error::Field("weight sum"))?;
        targets.push((total, state(blocks, &item["data"])?));
    }
    Ok(Provider::Weighted(targets, total))
}

fn pickles(blocks: &BlockRegistry, raw: &Value) -> Result<Provider, Error> {
    let values = &raw["values"];
    if raw["property"] != "pickles"
        || values["type"] != "minecraft:uniform"
        || values["min_inclusive"] != 1
        || values["max_inclusive"] != 4
        || raw["source"]["id"] != "minecraft:sea_pickle"
    {
        return Err(Error::Field("randomized int"));
    }
    let source = state(blocks, &raw["source"])?;
    let targets = ["1", "2", "3", "4"]
        .map(|n| replace(blocks, source.id, "pickles", n))
        .into_iter()
        .collect::<Result<_, _>>()?;
    Ok(Provider::Uniform(targets))
}

fn replace(blocks: &BlockRegistry, id: StateId, key: &str, value: &str) -> Result<Target, Error> {
    let output = blocks.state(id).ok_or(Error::Field("provider state"))?;
    let props = output
        .properties()
        .map(|(k, v)| (k, if k == key { value } else { v }));
    Target::resolve(blocks, blocks.state_id(output.name(), props)?)
}

// Holder sets keep tag order. A sorted membership set would change the
// selected coral for the same bounded draw.
fn coral_tag(data: &DataPack, tag: &str, names: &mut Vec<String>) -> Result<(), Error> {
    let raw = data.json(&format!("data/minecraft/tags/block/{tag}.json"))?;
    for entry in raw["values"].as_array().ok_or(Error::Field("coral tag"))? {
        let name = entry.as_str().ok_or(Error::Field("coral entry"))?;
        if tag == "corals" && name == "#minecraft:coral_plants" {
            coral_tag(data, "coral_plants", names)?;
        } else if name.starts_with("minecraft:") && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        } else {
            return Err(Error::Field("coral tag member"));
        }
    }
    Ok(())
}

fn corals(
    data: &DataPack,
    blocks: &BlockRegistry,
    raw: &Value,
    rotated: bool,
) -> Result<Provider, Error> {
    let (tag, direction) = if rotated {
        let source = &raw["state"];
        if source["type"] != "minecraft:random_block"
            || source["blocks"] != "#minecraft:wall_corals"
        {
            return Err(Error::Field("rotated coral"));
        }
        let direction = raw["direction"]
            .as_str()
            .filter(|name| super::SIDES.contains(name))
            .ok_or(Error::Field("coral rotation"))?;
        ("wall_corals", Some(direction))
    } else {
        if raw["blocks"] != "#minecraft:corals" {
            return Err(Error::Field("random block"));
        }
        ("corals", None)
    };
    let mut names = Vec::new();
    coral_tag(data, tag, &mut names)?;
    if !(1..=16).contains(&names.len()) {
        return Err(Error::Field("coral count"));
    }
    let mut targets = Vec::with_capacity(names.len());
    for name in names {
        let id = state_id(blocks, &name)?;
        targets.push(if let Some(face) = direction {
            replace(blocks, id, "facing", face)?
        } else {
            Target::resolve(blocks, id)?
        });
    }
    Ok(Provider::Uniform(targets))
}

fn index(random: &mut Random, size: usize) -> Result<usize, Error> {
    let len = i32::try_from(size).map_err(|_| Error::Field("state list"))?;
    Ok(random.next_int_bound(len)?.cast_unsigned() as usize)
}

impl Provider {
    pub(super) fn parse(
        data: &DataPack,
        blocks: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        if let Some(id) = raw.as_str() {
            let definition = data.worldgen("block_state_provider", id)?;
            return Ok(Self::Flowers(Box::new(Flowers::parse(
                blocks,
                &definition,
            )?)));
        }
        match raw["type"].as_str() {
            None if raw.get("type").is_none() => Ok(Self::Constant(state(blocks, raw)?)),
            Some("minecraft:weighted") => weighted(blocks, raw),
            Some("minecraft:randomized_int") => pickles(blocks, raw),
            Some("minecraft:random_block") => corals(data, blocks, raw, false),
            Some("minecraft:rotated") => corals(data, blocks, raw, true),
            _ => Err(Error::Field("block state provider")),
        }
    }

    pub(super) fn sample(&self, at: Pos, random: &mut Random) -> Result<Target, Error> {
        match self {
            Self::Constant(target) => Ok(*target),
            Self::Uniform(targets) => Ok(targets[index(random, targets.len())?]),
            Self::Weighted(entries, total) => {
                let ticket = random.next_int_bound(*total)?;
                entries
                    .iter()
                    .find(|(limit, _)| ticket < *limit)
                    .map(|&(_, target)| target)
                    .ok_or(Error::Field("weight total"))
            }
            Self::Flowers(flowers) => flowers.sample(at, random),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_worldgen::random::Xoroshiro;
    use serde_json::json;

    #[test]
    fn bad_weights_are_rejected_and_a_single_choice_draws_once() {
        let blocks = BlockRegistry::from_report(&json!({
            "minecraft:pumpkin":{"states":[{"id":0,"default":true}]}
        }))
        .unwrap();
        for weight in [0_i64, -1, i64::MAX] {
            let entry = json!({"entries":[{"data":"minecraft:pumpkin","weight":weight}]});
            assert!(weighted(&blocks, &entry).is_err());
        }
        let entry = json!({"entries":[{"data":"minecraft:pumpkin","weight":1}]});
        let provider = weighted(&blocks, &entry).unwrap();
        let mut random = Random::new(Xoroshiro::new(0));
        assert_eq!(
            provider.sample([0; 3], &mut random).unwrap().id,
            StateId::new(0)
        );
        assert_eq!(random.count(), 1);
    }
}
