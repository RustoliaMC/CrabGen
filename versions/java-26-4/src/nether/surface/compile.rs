//! Material rule subset required by the unmodified Nether.

use super::{
    Biomes, BlockRegistry, Condition, DataPack, Error, LegacyFactory, NOISES, PositionalRandom,
    RandomSource, Rule,
};
use serde_json::Value;

pub(super) fn nether(
    data: &DataPack,
    blocks: &BlockRegistry,
    biomes: &Biomes,
    random: LegacyFactory,
) -> Result<Rule, Error> {
    let compiler = Compiler {
        data,
        blocks,
        biomes,
        random,
    };
    compiler.rule(&data.worldgen("material_rule", "nether")?, 0)
}

struct Compiler<'a> {
    data: &'a DataPack,
    blocks: &'a BlockRegistry,
    biomes: &'a Biomes,
    random: LegacyFactory,
}

impl Compiler<'_> {
    fn rule(&self, node: &Value, depth: u8) -> Result<Rule, Error> {
        if depth >= 32 {
            return Err(Error::Profile("material recursion"));
        }
        if let Some(name) = node.as_str() {
            return self.rule(&self.data.worldgen("material_rule", name)?, depth + 1);
        }
        match text(node, "type")? {
            "minecraft:block" => {
                let name = text(node, "result_state")?;
                let state = self
                    .blocks
                    .default_state(name)
                    .ok_or(Error::Profile("material block"))?;
                Ok(Rule::Block(state))
            }
            "minecraft:condition" => Ok(Rule::If(
                self.condition(&node["if_true"], depth + 1)?,
                Box::new(self.rule(&node["then_run"], depth + 1)?),
            )),
            "minecraft:sequence" => {
                let parts = node["sequence"]
                    .as_array()
                    .ok_or(Error::Profile("material sequence"))?;
                let rules = parts
                    .iter()
                    .map(|part| self.rule(part, depth + 1))
                    .collect::<Result<_, _>>()?;
                Ok(Rule::Sequence(rules))
            }
            _ => Err(Error::Profile("material rule")),
        }
    }

    fn condition(&self, node: &Value, depth: u8) -> Result<Condition, Error> {
        if depth >= 32 {
            return Err(Error::Profile("condition recursion"));
        }
        if let Some(name) = node.as_str() {
            return self.condition(&self.data.worldgen("material_condition", name)?, depth + 1);
        }
        let flag = |key: &'static str| node[key].as_bool().ok_or(Error::Profile(key));
        let number = |key: &'static str| node[key].as_f64().ok_or(Error::Profile(key));
        Ok(match text(node, "type")? {
            "minecraft:not" => {
                Condition::Not(Box::new(self.condition(&node["invert"], depth + 1)?))
            }
            "minecraft:hole" => Condition::Hole,
            "minecraft:biome" => {
                let id = self
                    .biomes
                    .id(text(node, "biome_is")?)
                    .ok_or(Error::Profile("material biome"))?;
                Condition::Biome(id)
            }
            "minecraft:noise_threshold" => {
                let name = text(node, "noise")?;
                let index = NOISES
                    .iter()
                    .position(|s| *s == name)
                    .ok_or(Error::Profile("material noise"))?;
                Condition::Noise {
                    index,
                    min: number("min_threshold")?,
                    max: number("max_threshold")?,
                }
            }
            "minecraft:stone_depth"
                if node["offset"] == 0 && node["secondary_depth_range"] == 0 =>
            {
                let ceiling = match text(node, "surface_type")? {
                    "ceiling" => true,
                    "floor" => false,
                    _ => return Err(Error::Profile("surface_type")),
                };
                Condition::Stone {
                    ceiling,
                    surface: flag("add_surface_depth")?,
                }
            }
            "minecraft:y_above" if node["surface_depth_multiplier"] == 0 => Condition::Height {
                level: anchor(&node["anchor"])?,
                stone: flag("add_stone_depth")?,
            },
            "minecraft:vertical_gradient" => {
                let bottom = anchor(&node["true_at_and_below"])?;
                let top = anchor(&node["false_at_and_above"])?;
                if bottom >= top {
                    return Err(Error::Profile("vertical_gradient"));
                }
                let random = self
                    .random
                    .by_name(text(node, "random_name")?)
                    .fork_positional();
                Condition::Gradient {
                    random,
                    bottom,
                    top,
                }
            }
            _ => return Err(Error::Profile("material condition")),
        })
    }
}

fn text<'a>(node: &'a Value, key: &'static str) -> Result<&'a str, Error> {
    node[key].as_str().ok_or(Error::Profile(key))
}

fn anchor(node: &Value) -> Result<i32, Error> {
    let level = |key: &str| {
        node[key]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| (0..=127).contains(n))
    };
    level("absolute")
        .or_else(|| level("above_bottom"))
        .or_else(|| level("below_top").map(|n| 127 - n))
        .ok_or(Error::Profile("vertical anchor"))
}
