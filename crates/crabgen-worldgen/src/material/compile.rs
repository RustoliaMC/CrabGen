//! Decode the pinned material rule and condition trees at world setup.

use super::{
    Anchor, Biomes, BlockRegistry, Condition, DataPack, Error, NormalNoise, PositionalRandom,
    RandomSource, Rule, XoroshiroFactory,
};
use crate::random::Xoroshiro;
use serde_json::Value;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Error>;

pub(super) fn overworld(
    seed: i64,
    biomes: &Biomes,
    data: &DataPack,
    registry: &BlockRegistry,
) -> Result<(Rule, Vec<NormalNoise>)> {
    let profile = data.worldgen("noise_settings", biomes.router().preset().settings())?;
    let mut compiler = Compiler {
        biomes,
        data,
        registry,
        random: Xoroshiro::new(seed).fork_positional(),
        indices: BTreeMap::new(),
        noises: Vec::new(),
    };
    let root = compiler.rule(&profile["material_rule"], 0)?;
    // 26.3 supplies the final solid in noise settings. In 26.4 the
    // terminal state is already part of the material rule sequence.
    let root = if profile.get("default_block").is_some() {
        let name = text(&profile, "default_block")?;
        let state = registry
            .default_state(name)
            .ok_or_else(|| Error::Unsupported(name.into()))?;
        Rule::Sequence(vec![root, Rule::Block(state)])
    } else {
        root
    };
    Ok((root, compiler.noises))
}

struct Compiler<'a> {
    biomes: &'a Biomes,
    data: &'a DataPack,
    registry: &'a BlockRegistry,
    random: XoroshiroFactory,
    indices: BTreeMap<String, usize>,
    noises: Vec<NormalNoise>,
}

fn text<'a>(v: &'a Value, key: &'static str) -> Result<&'a str> {
    v[key].as_str().ok_or(Error::Field(key))
}

fn integer(v: &Value, key: &'static str) -> Result<i32> {
    v[key]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|v| (-4096..=4096).contains(v))
        .ok_or(Error::Field(key))
}

fn flag(v: &Value, key: &'static str) -> Result<bool> {
    v[key].as_bool().ok_or(Error::Field(key))
}

fn number(v: &Value, key: &'static str) -> Result<f64> {
    v[key].as_f64().ok_or(Error::Field(key))
}

fn anchor(v: &Value) -> Result<i32> {
    if v.get("above_bottom").is_some() {
        Ok(integer(v, "above_bottom")? - 64)
    } else if v.get("below_top").is_some() {
        Ok(319 - integer(v, "below_top")?)
    } else {
        integer(v, "absolute")
    }
}

impl Compiler<'_> {
    fn rule(&mut self, v: &Value, depth: usize) -> Result<Rule> {
        if depth > 64 {
            return Err(Error::TooDeep);
        }
        if let Some(name) = v.as_str() {
            return self.rule(&self.data.worldgen("material_rule", name)?, depth + 1);
        }
        let block = |key| {
            let name = text(v, key)?;
            self.registry
                .default_state(name)
                .ok_or_else(|| Error::Unsupported(name.into()))
        };
        let density = |key| {
            let name = text(v, key)?;
            self.biomes
                .router()
                .resolve(name)
                .ok_or_else(|| Error::Unsupported(name.into()))
        };
        match text(v, "type")? {
            "minecraft:block" => Ok(Rule::Block(block("result_state")?)),
            "minecraft:bandlands" => Ok(Rule::Bands),
            "minecraft:sequence" => {
                let rows = v["sequence"].as_array().ok_or(Error::Field("sequence"))?;
                Ok(Rule::Sequence(
                    rows.iter()
                        .map(|v| self.rule(v, depth + 1))
                        .collect::<Result<_>>()?,
                ))
            }
            "minecraft:condition" => Ok(Rule::If(
                self.condition(&v["if_true"], depth + 1)?,
                Box::new(self.rule(&v["then_run"], depth + 1)?),
            )),
            "minecraft:ore_vein" => Ok(Rule::Vein {
                density: density("density")?,
                richness: density("richness")?,
                gap: density("filler_gap")?,
                ore: block("ore_block")?,
                raw: block("raw_ore_block")?,
                filler: block("filler_block")?,
            }),
            other => Err(Error::Unsupported(other.into())),
        }
    }

    fn condition(&mut self, v: &Value, depth: usize) -> Result<Condition> {
        if depth > 64 {
            return Err(Error::TooDeep);
        }
        if let Some(name) = v.as_str() {
            return self.condition(&self.data.worldgen("material_condition", name)?, depth + 1);
        }
        match text(v, "type")? {
            "minecraft:above_preliminary_surface" => Ok(Condition::Above),
            "minecraft:steep" => Ok(Condition::Steep),
            "minecraft:hole" => Ok(Condition::Hole),
            "minecraft:not" => Ok(Condition::Not(Box::new(
                self.condition(&v["invert"], depth + 1)?,
            ))),
            "minecraft:biome" => self.biome(&v["biome_is"]),
            "minecraft:noise_threshold" => self.noise(v),
            "minecraft:vertical_gradient" => Ok(Condition::Gradient {
                random: self
                    .random
                    .by_name(text(v, "random_name")?)
                    .fork_positional(),
                bottom: anchor(&v["true_at_and_below"])?,
                top: anchor(&v["false_at_and_above"])?,
            }),
            "minecraft:stone_depth" => Ok(Condition::Stone {
                ceiling: match text(v, "surface_type")? {
                    "ceiling" => true,
                    "floor" => false,
                    _ => return Err(Error::Field("surface_type")),
                },
                offset: integer(v, "offset")?,
                surface: flag(v, "add_surface_depth")?,
                secondary: integer(v, "secondary_depth_range")?,
            }),
            kind @ ("minecraft:y_above" | "minecraft:water") => Ok(Condition::Height {
                anchor: if kind == "minecraft:water" {
                    Anchor::Water(integer(v, "offset")?)
                } else {
                    Anchor::Absolute(anchor(&v["anchor"])?)
                },
                multiplier: integer(v, "surface_depth_multiplier")?,
                stone: flag(v, "add_stone_depth")?,
            }),
            other => Err(Error::Unsupported(other.into())),
        }
    }

    fn biome(&self, v: &Value) -> Result<Condition> {
        let values = v
            .as_array()
            .map_or_else(|| std::slice::from_ref(v), Vec::as_slice);
        let ids = values
            .iter()
            .map(|v| {
                let name = v.as_str().ok_or(Error::Field("biome_is"))?;
                self.biomes
                    .id(name)
                    .ok_or_else(|| Error::Unsupported(name.into()))
            })
            .collect::<Result<_>>()?;
        Ok(Condition::Biome(ids))
    }

    fn noise(&mut self, v: &Value) -> Result<Condition> {
        let name = text(v, "noise")?;
        let index = if let Some(&index) = self.indices.get(name) {
            index
        } else {
            let index = self.noises.len();
            self.noises
                .push(self.biomes.router().noise(self.data, name)?);
            self.indices.insert(name.into(), index);
            index
        };
        Ok(Condition::Noise {
            index,
            volumetric: v
                .get("is_3d")
                .map(|_| flag(v, "is_3d"))
                .transpose()?
                .unwrap_or(false),
            min: number(v, "min_threshold")?,
            max: number(v, "max_threshold")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn anchors_resolve_from_inclusive_build_bounds() {
        assert_eq!(anchor(&json!({"absolute":0})).unwrap(), 0);
        assert_eq!(anchor(&json!({"above_bottom":5})).unwrap(), -59);
        assert_eq!(anchor(&json!({"below_top":0})).unwrap(), 319);
        assert!(anchor(&json!({"below_top": i64::MAX})).is_err());
        assert!(anchor(&json!({})).is_err());
    }
}
