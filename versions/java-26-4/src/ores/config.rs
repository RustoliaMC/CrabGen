//! Compile the pinned replacement tests into per-state masks and a height check.

use super::{Error, Ores};
use crate::heightmaps;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use serde_json::Value;
use std::collections::BTreeMap;

const TAGS: [&str; 7] = [
    "air",
    "base_stone_overworld",
    "stone_ore_replaceables",
    "deepslate_ore_replaceables",
    "height_specific_ore_replaceables",
    "ice_cave_ore_replaceables",
    "base_stone_nether",
];
const NETHERRACK: u8 = 1 << 7;

#[derive(Debug, Clone, Copy)]
pub(super) struct State(u8);

impl State {
    pub(super) fn air(self) -> bool {
        self.0 & 1 != 0
    }
}

#[derive(Debug)]
struct Target {
    mask: u8,
    low: i32,
    high: i32,
    output: StateId,
}

fn number(raw: &Value) -> Result<i32, Error> {
    raw.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(Error::Field("height"))
}

fn tag(raw: &Value) -> Result<u8, Error> {
    if raw["predicate_type"] != "minecraft:tag_match" {
        return Err(Error::Field("tag match"));
    }
    let name = raw["tag"]
        .as_str()
        .and_then(|s| s.strip_prefix("minecraft:"))
        .ok_or(Error::Field("tag"))?;
    TAGS.iter()
        .position(|&t| t == name)
        .map(|i| 1 << i)
        .ok_or(Error::Field("tag"))
}

// The first child of an ice-cave sequence also accepts either of
// two tags inside a height-constrained rule.
fn combined_tags(rule: &Value) -> Result<u8, Error> {
    if rule["predicate_type"] == "minecraft:any_of" {
        let Some([a, b]) = rule["rules"].as_array().map(Vec::as_slice) else {
            return Err(Error::Field("any_of"));
        };
        return Ok(tag(a)? | tag(b)?);
    }
    tag(rule)
}

impl Target {
    fn parse(raw: &Value, blocks: &BlockRegistry) -> Result<Self, Error> {
        let output = raw["state"]
            .as_str()
            .and_then(|id| blocks.default_state(id))
            .ok_or(Error::Field("replacement block"))?;
        let rule = &raw["target"];
        let mut low = i32::MIN;
        let mut high = i32::MAX;
        let mask = match rule["predicate_type"].as_str() {
            Some("minecraft:tag_match") => tag(rule)?,
            Some("minecraft:block_match") if rule["block"] == "minecraft:netherrack" => NETHERRACK,
            Some("minecraft:all_of") => {
                let Some([height, blocks]) = rule["rules"].as_array().map(Vec::as_slice) else {
                    return Err(Error::Field("all_of"));
                };
                if height["predicate_type"] != "minecraft:height_match" {
                    return Err(Error::Field("height_match"));
                }
                low = number(&height["min_inclusive"])?;
                high = number(&height["max_inclusive"])?;
                if low > high {
                    return Err(Error::Field("height range"));
                }
                combined_tags(blocks)?
            }
            Some("minecraft:any_of") => combined_tags(rule)?,
            _ => return Err(Error::Field("target")),
        };
        Ok(Self {
            mask,
            low,
            high,
            output,
        })
    }
}

#[derive(Debug)]
pub(super) struct Feature {
    pub(super) size: u8,
    pub(super) discard: f32,
    pub(super) scattered: bool,
    targets: Vec<Target>,
}

impl Feature {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the stock codec stores this probability as a float"
    )]
    fn parse(raw: &Value, blocks: &BlockRegistry, scattered: bool) -> Result<Self, Error> {
        let size = raw["size"]
            .as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .filter(|n| (1..=64).contains(n))
            .ok_or(Error::Field("size"))?;
        let discard = raw["discard_chance_on_air_exposure"]
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or(Error::Field("discard_chance_on_air_exposure"))? as f32;
        let targets = raw["targets"]
            .as_array()
            .filter(|v| (1..=4).contains(&v.len()))
            .ok_or(Error::Field("targets"))?
            .iter()
            .map(|entry| Target::parse(entry, blocks))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            size,
            discard,
            scattered,
            targets,
        })
    }

    pub(super) fn replacement(&self, old: State, y: i32) -> Option<StateId> {
        self.targets
            .iter()
            .find(|t| old.0 & t.mask != 0 && (t.low..=t.high).contains(&y))
            .map(|t| t.output)
    }
}

impl Ores {
    /// Add the inline ore children from a resolved feature graph.
    ///
    /// # Errors
    ///
    /// Rejects unsupported inline rules and missing replacement states.
    pub fn with_branches(
        mut self,
        blocks: &BlockRegistry,
        graph: &crate::branches::Branches,
    ) -> Result<Self, Error> {
        for leaf in graph.terminals() {
            if leaf.kind == "minecraft:ore" && !self.supports(leaf.id) {
                self.features.insert(
                    leaf.id.to_owned(),
                    Feature::parse(leaf.definition, blocks, false)?,
                );
            }
        }
        Ok(self)
    }

    /// Load the 26.4 configured ore registry and resolve all state masks.
    /// Supply a block registry from the same verified data cache.
    ///
    /// # Errors
    ///
    /// Rejects malformed resources, tags, target tests and unknown blocks.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let tags = TAGS
            .map(|name| heightmaps::tag(data, blocks, name))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let mut states = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let name = blocks.state(id).ok_or(Error::State(id))?.name();
            let mut mask = if name == "minecraft:netherrack" {
                NETHERRACK
            } else {
                0
            };
            for (index, tag) in tags.iter().enumerate() {
                if tag.contains(name) {
                    mask |= 1 << index;
                }
            }
            states.push(State(mask));
        }
        let mut features = BTreeMap::new();
        for path in data.paths() {
            let Some(key) = path
                .strip_prefix("data/minecraft/worldgen/feature/")
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            let raw = data.json(path)?;
            let scattered = match raw["type"].as_str() {
                Some("minecraft:ore") => false,
                Some("minecraft:scattered_ore") => true,
                _ => continue,
            };
            features.insert(
                format!("minecraft:{key}"),
                Feature::parse(&raw, blocks, scattered)?,
            );
        }
        if features.is_empty() {
            return Err(Error::Field("registry"));
        }
        Ok(Self {
            features,
            states: states.into_boxed_slice(),
        })
    }
}

#[cfg(test)]
pub(super) fn example(blocks: &BlockRegistry) -> Ores {
    let raw = serde_json::json!({
        "size": 64, "discard_chance_on_air_exposure": 0.0,
        "targets": [{
            "target":{"predicate_type":"minecraft:tag_match","tag":"minecraft:stone_ore_replaceables"},
            "state":"minecraft:iron_ore"
        }]
    });
    Ores {
        states: vec![State(1 << 2), State(0), State(1)].into_boxed_slice(),
        features: BTreeMap::from([
            (
                "regular".to_owned(),
                Feature::parse(&raw, blocks, false).unwrap(),
            ),
            (
                "scatter".to_owned(),
                Feature::parse(&raw, blocks, true).unwrap(),
            ),
        ]),
    }
}
