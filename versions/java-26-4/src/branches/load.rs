//! Resolve each named resource once and preserve child paths for inline nodes.

use super::{Action, Branches, Error, Modifiers, Nested, Node, Value};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::collections::{BTreeMap, BTreeSet};

struct Compiler<'a> {
    data: &'a DataPack,
    blocks: &'a BlockRegistry,
    graph: Branches,
    active: BTreeSet<String>,
}

fn path(parent: &str, field: &str) -> String {
    let separator = if parent.contains('#') { "/" } else { "#/" };
    format!("{parent}{separator}{field}")
}

impl Branches {
    /// Compile the graph reachable from all top-level Overworld slots.
    /// Pass [`Modifiers::with_blocks`] from the same pinned cache.
    ///
    /// # Errors
    ///
    /// Rejects missing resources, cycles, malformed branch parameters or
    /// invalid nested placements.
    pub fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        modifiers: &Modifiers,
    ) -> Result<Self, Error> {
        let mut compiler = Compiler {
            data,
            blocks,
            graph: Self {
                nodes: BTreeMap::new(),
                children: BTreeMap::new(),
            },
            active: BTreeSet::new(),
        };
        for id in modifiers.roots()? {
            compiler.node(&Value::String(id.to_owned()), String::new())?;
        }
        Ok(compiler.graph)
    }

    /// Include every named feature pool element in village and abandoned
    /// camp pools, sharing any existing biome decoration nodes. Call this
    /// before compiling terminal catalogs such as [`crate::trees::Trees`].
    /// Use [`Self::visit_placed`] with the structure's existing random stream.
    ///
    /// # Errors
    ///
    /// Fails on incomplete or malformed 26.4 pools or unsupported placement
    /// modifiers. The caller still supplies the terminal algorithms.
    pub fn with_settlement_placements(
        self,
        data: &DataPack,
        blocks: &BlockRegistry,
    ) -> Result<Self, Error> {
        let mut compiler = Compiler {
            data,
            blocks,
            graph: self,
            active: BTreeSet::new(),
        };
        let mut ids = BTreeSet::new();
        for path in data.paths().filter(|path| {
            path.strip_prefix("data/minecraft/worldgen/template_pool/")
                .and_then(|key| key.strip_suffix(".json"))
                .is_some_and(|key| {
                    key.starts_with("village/") || key.starts_with("abandoned_camp/")
                })
        }) {
            let pool = data.json(path)?;
            let entries = pool["elements"]
                .as_array()
                .ok_or(Error::Field("pool elements"))?;
            for entry in entries {
                let element = &entry["element"];
                match element["element_type"].as_str() {
                    Some("minecraft:feature_pool_element") => {
                        let raw = &element["feature"];
                        if !raw.is_string() {
                            return Err(Error::Field("named settlement feature"));
                        }
                        ids.insert(compiler.child(raw, path, "feature")?);
                    }
                    Some(
                        "minecraft:legacy_single_pool_element" | "minecraft:empty_pool_element",
                    ) => (),
                    _ => return Err(Error::Field("settlement element")),
                }
            }
        }
        if ids.len() != 34 {
            return Err(Error::Field("settlement feature coverage"));
        }
        Ok(compiler.graph)
    }

    /// Compile the ancient city pool's named sculk patch and overlay in
    /// addition to the existing biome and optional settlement placements.
    ///
    /// # Errors
    ///
    /// Rejects a missing or unsupported city sculk pool or nested placement.
    pub fn with_ancient_city(self, data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut compiler = Compiler {
            data,
            blocks,
            graph: self,
            active: BTreeSet::new(),
        };
        let pool = data.worldgen("template_pool", "minecraft:ancient_city/sculk")?;
        let feature = &pool["elements"][0]["element"]["feature"];
        if feature != "minecraft:sculk_patch_ancient_city" {
            return Err(Error::Field("ancient city sculk pool"));
        }
        compiler.child(feature, "minecraft:ancient_city/sculk", "feature")?;
        Ok(compiler.graph)
    }
}

fn items(raw: &Value) -> Result<&[Value], Error> {
    raw["features"]
        .as_array()
        .filter(|list| (1..=32).contains(&list.len()))
        .map(Vec::as_slice)
        .ok_or(Error::Field("features"))
}

fn id(value: &Value, inline: String) -> Result<String, Error> {
    match value {
        Value::String(name) if name.starts_with("minecraft:") && !name.contains('#') => {
            Ok(name.clone())
        }
        Value::Object(_) if !inline.is_empty() => Ok(inline),
        _ => Err(Error::Field("child reference")),
    }
}

impl Compiler<'_> {
    fn child(&mut self, raw: &Value, parent: &str, field: &str) -> Result<String, Error> {
        let key = id(raw, path(parent, field))?;
        if self.graph.children.contains_key(&key) {
            return Ok(key);
        }
        let data = if raw.is_string() {
            self.data.worldgen("placed_feature", &key)?
        } else {
            raw.clone()
        };
        let config = self.node(&data["feature"], path(&key, "feature"))?;
        let chain = Nested::compile(&data, config, self.blocks)?;
        self.graph.children.insert(key.clone(), chain);
        Ok(key)
    }

    fn node(&mut self, raw: &Value, inline: String) -> Result<String, Error> {
        let key = id(raw, inline)?;
        if self.graph.nodes.contains_key(&key) {
            return Ok(key);
        }
        if self.active.len() >= 16 || !self.active.insert(key.clone()) {
            return Err(Error::Depth(key));
        }
        let data = if raw.is_string() {
            self.data.worldgen("feature", &key)?
        } else {
            raw.clone()
        };
        let kind = data["type"]
            .as_str()
            .ok_or(Error::Field("type"))?
            .to_owned();
        let action = self.action(&key, &kind, data)?;
        self.active.remove(&key);
        self.graph.nodes.insert(key.clone(), Node { kind, action });
        Ok(key)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the game's random selector stores chances as floats"
    )]
    fn action(&mut self, key: &str, kind: &str, data: Value) -> Result<Action, Error> {
        Ok(match kind {
            "minecraft:random_selector" => {
                let mut chances = Vec::new();
                for (index, entry) in items(&data)?.iter().enumerate() {
                    let chance = entry["chance"]
                        .as_f64()
                        .filter(|x| (0.0..=1.0).contains(x))
                        .ok_or(Error::Field("chance"))? as f32;
                    let child =
                        self.child(&entry["feature"], key, &format!("features/{index}/feature"))?;
                    chances.push((chance, child));
                }
                Action::Ordered(chances, self.child(&data["default"], key, "default")?)
            }
            "minecraft:random_boolean_selector" => Action::Boolean {
                yes: self.child(&data["feature_true"], key, "feature_true")?,
                no: self.child(&data["feature_false"], key, "feature_false")?,
            },
            "minecraft:weighted_random_selector" => {
                let mut total = 0_i32;
                let mut weighted = Vec::new();
                for (index, entry) in items(&data)?.iter().enumerate() {
                    let weight = entry["weight"]
                        .as_i64()
                        .and_then(|x| i32::try_from(x).ok())
                        .filter(|x| *x > 0)
                        .ok_or(Error::Field("weight"))?;
                    total = total
                        .checked_add(weight)
                        .ok_or(Error::Field("weight sum"))?;
                    let child =
                        self.child(&entry["data"], key, &format!("features/{index}/data"))?;
                    weighted.push((total, child));
                }
                Action::Weighted(weighted, total)
            }
            "minecraft:simple_random_selector" | "minecraft:sequence" | "minecraft:overlay" => {
                let children = items(&data)?
                    .iter()
                    .enumerate()
                    .map(|(i, child)| self.child(child, key, &format!("features/{i}")))
                    .collect::<Result<Vec<_>, _>>()?;
                match kind {
                    "minecraft:sequence" => Action::Sequence(children),
                    "minecraft:overlay" => Action::Overlay(children),
                    _ => Action::Uniform(children),
                }
            }
            _ => {
                let field = match kind {
                    "minecraft:root_system" | "minecraft:coral_tree" | "minecraft:coral_claw" => {
                        Some("feature")
                    }
                    "minecraft:vegetation_patch" | "minecraft:waterlogged_vegetation_patch" => {
                        Some("vegetation_feature")
                    }
                    _ => None,
                };
                let child = field
                    .map(|field| self.child(&data[field], key, field))
                    .transpose()?;
                Action::Leaf {
                    definition: data,
                    child,
                }
            }
        })
    }
}
