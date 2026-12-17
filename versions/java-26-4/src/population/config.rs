//! Initial creature tables from the biome environment attributes.

use super::{BTreeMap, Column, Creature, DataPack, Error, Group, Random, RandomSource};
use serde_json::Value;

const SPAWNS: &str = "minecraft:gameplay/natural_mob_spawns";
const CHANCE: &str = "minecraft:gameplay/creature_world_gen_spawn_probability";

pub(super) fn profiles(data: &DataPack) -> Result<BTreeMap<String, Profile>, Error> {
    let names = data.json("data/minecraft/tags/worldgen/biome/is_overworld.json")?;
    let names = names["values"]
        .as_array()
        .ok_or(Error::Field("Overworld biome list"))?;
    let mut profiles = BTreeMap::new();
    for name in names {
        let id = name.as_str().ok_or(Error::Field("biome name"))?;
        let raw = data.worldgen("biome", id)?;
        let profile = Profile::parse(&raw["attributes"])?;
        if profiles.insert(id.to_owned(), profile).is_some() {
            return Err(Error::Field("duplicate biome"));
        }
    }
    Ok(profiles)
}

#[derive(Debug, Clone, Copy)]
enum Count {
    Fixed(u8),
    Uniform(u8, u8),
}

impl Count {
    fn parse(raw: &Value) -> Result<Self, Error> {
        let size = |v: &Value| {
            v.as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=8).contains(n))
                .ok_or(Error::Field("group size"))
        };
        if raw["type"] == "minecraft:uniform" {
            let min = size(&raw["min_inclusive"])?;
            let max = size(&raw["max_inclusive"])?;
            if min > max {
                return Err(Error::Field("group interval"));
            }
            Ok(Self::Uniform(min, max))
        } else {
            Ok(Self::Fixed(size(raw)?))
        }
    }

    fn sample(self, random: &mut Random) -> Result<u8, Error> {
        match self {
            Self::Fixed(n) => Ok(n),
            Self::Uniform(lo, hi) => {
                let offset = random.next_int_bound(i32::from(hi - lo) + 1)?;
                u8::try_from(i32::from(lo) + offset).map_err(|_| Error::Field("group size"))
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct Entry {
    pub(super) creature: Creature,
    pub(super) weight: i32,
    count: Count,
}

#[derive(Debug)]
pub(super) struct Profile {
    pub(super) probability: f32,
    pub(super) entries: Vec<Entry>,
    total: i32,
}

impl Profile {
    pub(super) fn parse(attributes: &Value) -> Result<Self, Error> {
        let setting = &attributes[SPAWNS];
        if setting["modifier"] != "overlay" {
            return Err(Error::Field("spawn table modifier"));
        }
        let probability = if let Some(v) = attributes.get(CHANCE) {
            serde_json::from_value::<f32>(v.clone())
                .ok()
                .filter(|p| (0.0..1.0).contains(p))
                .ok_or(Error::Field("spawn probability"))?
        } else {
            0.1
        };
        let categories = setting["argument"]["spawns_by_category"]
            .as_object()
            .ok_or(Error::Field("spawn categories"))?;
        let mut entries = Vec::new();
        let mut total = 0i32;
        if let Some(list) = categories.get("creature") {
            for item in list.as_array().ok_or(Error::Field("creature list"))? {
                let name = item["type"].as_str().ok_or(Error::Field("creature type"))?;
                let weight = item["weight"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .filter(|&n| n > 0)
                    .ok_or(Error::Field("creature weight"))?;
                total = total
                    .checked_add(weight)
                    .ok_or(Error::Field("total weight"))?;
                entries.push(Entry {
                    creature: Creature::parse(name)?,
                    weight,
                    count: Count::parse(&item["count"])?,
                });
            }
        }
        Ok(Self {
            probability,
            entries,
            total,
        })
    }

    pub(super) fn draw(
        &self,
        random: &mut Random,
        index: u64,
        [x, z]: Column,
    ) -> Result<Group, Error> {
        let mut ticket = random.next_int_bound(self.total)?;
        for entry in &self.entries {
            ticket -= entry.weight;
            if ticket < 0 {
                return Ok(Group {
                    index,
                    creature: entry.creature,
                    size: entry.count.sample(random)?,
                    anchor: [
                        x + random.next_int_bound(16)?,
                        z + random.next_int_bound(16)?,
                    ],
                });
            }
        }
        Err(Error::Field("total weight"))
    }
}
