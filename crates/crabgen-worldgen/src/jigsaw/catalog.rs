//! Compact pool index. Keep connector metadata and dimensions, discard blocks.

use super::{
    BlockRegistry, DataPack, Error, Pools, Pos, Random, Rotation, Transform, number, shuffle, text,
};
use crate::templates::Template;
use crabgen_nbt::{Compound, Tag, TagType};
use serde_json::Value;
use std::{cmp::Reverse, collections::BTreeMap, sync::Arc};

/// Immutable, registry-bound pool index. Decoded template blocks are discarded.
#[derive(Debug)]
pub struct Catalog {
    index: BTreeMap<String, Pool>,
    pub(super) family: Pools,
    pub(super) fingerprint: String,
}

#[derive(Debug)]
pub(super) struct Pool {
    pub fallback: String,
    pub entries: Vec<Option<Arc<Element>>>,
    pub height: i32,
}

#[derive(Debug)]
pub(super) struct Element {
    pub tag: Arc<Compound>,
    pub rigid: bool,
    shape: Arc<Shape>,
}

#[derive(Debug)]
struct Shape {
    size: Pos,
    joints: Vec<Joint>,
}

#[derive(Debug, Clone)]
pub(super) struct Joint {
    position: Pos,
    front: Pos,
    top: Pos,
    pub name: Option<String>,
    pub pool: String,
    pub target: String,
    pub rollable: bool,
    pub placement: i32,
    selection: i32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Connector<'a> {
    pub joint: &'a Joint,
    pub position: Pos,
    pub front: Pos,
    pub top: Pos,
}

impl Connector<'_> {
    pub(super) fn exit(self) -> Pos {
        std::array::from_fn(|i| self.position[i] + self.front[i])
    }

    pub(super) fn accepts(self, child: Self) -> bool {
        self.front == child.front.map(|v| -v)
            && (self.joint.rollable || self.top == child.top)
            && child
                .joint
                .name
                .as_ref()
                .is_none_or(|n| n == &self.joint.target)
    }
}

impl Element {
    pub(super) fn size(&self) -> Pos {
        self.shape.size
    }

    pub(super) fn connectors(
        &self,
        origin: Pos,
        rotation: Rotation,
        random: &mut Random,
    ) -> Result<Vec<Connector<'_>>, Error> {
        let turn = Transform {
            rotation,
            ..Transform::default()
        };
        let move_to = Transform { origin, ..turn };
        let mut result = Vec::with_capacity(self.shape.joints.len());
        for joint in &self.shape.joints {
            result.push(Connector {
                joint,
                position: move_to.block(joint.position)?,
                front: turn.block(joint.front)?,
                top: turn.block(joint.top)?,
            });
        }
        shuffle(random, &mut result)?;
        result.sort_by_key(|joint| Reverse(joint.joint.selection));
        Ok(result)
    }
}

impl Catalog {
    pub(super) fn pool(&self, name: &str) -> Result<&Pool, Error> {
        self.index.get(name).ok_or_else(|| Error::Pool(name.into()))
    }

    /// Load the selected family and its empty fallback from the active cache.
    ///
    /// # Errors
    /// Returns an error for mismatched registries or malformed pools and templates.
    pub fn load(data: &DataPack, registry: &BlockRegistry, family: Pools) -> Result<Self, Error> {
        if !registry.is_for(data) {
            return Err(crate::templates::Error::Registry.into());
        }
        let mut pools = BTreeMap::new();
        let mut loader = Loader {
            data,
            registry,
            shapes: BTreeMap::new(),
        };
        for path in data.paths() {
            let Some(id) = path
                .strip_prefix("data/minecraft/worldgen/template_pool/")
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            if !family.contains(id) {
                continue;
            }
            let root = data.json(path)?;
            let fallback = text(&root, "fallback")?.to_owned();
            let mut height = 0;
            let mut entries = Vec::new();
            for row in root["elements"]
                .as_array()
                .ok_or(Error::Field("elements"))?
            {
                let value = &row["element"];
                let weight = number(row, "weight")?;
                if !(1..=150).contains(&weight) {
                    return Err(Error::Field("pool weight"));
                }
                let element = if text(value, "element_type")? == "minecraft:empty_pool_element" {
                    None
                } else {
                    let shape = loader.shape(value)?;
                    height = height.max(shape.size[1]);
                    let rigid = match text(value, "projection")? {
                        "rigid" => true,
                        "terrain_matching" if family == Pools::Overworld => false,
                        _ => return Err(Error::Field("projection")),
                    };
                    let Tag::Compound(tag) = element_nbt(value)? else {
                        return Err(Error::Field("element"));
                    };
                    Some(Arc::new(Element {
                        tag: Arc::new(tag),
                        rigid,
                        shape,
                    }))
                };
                entries.extend((0..weight).map(|_| element.clone()));
            }
            pools.insert(
                format!("minecraft:{id}"),
                Pool {
                    fallback,
                    entries,
                    height,
                },
            );
        }
        Ok(Self {
            index: pools,
            family,
            fingerprint: data.fingerprint().to_owned(),
        })
    }
}

struct Loader<'a> {
    data: &'a DataPack,
    registry: &'a BlockRegistry,
    shapes: BTreeMap<String, Arc<Shape>>,
}

impl Loader<'_> {
    fn shape(&mut self, element: &Value) -> Result<Arc<Shape>, Error> {
        match text(element, "element_type")? {
            "minecraft:single_pool_element" | "minecraft:legacy_single_pool_element" => {
                self.single(text(element, "location")?)
            }
            "minecraft:feature_pool_element" => Ok(Arc::new(Shape {
                size: [1; 3],
                joints: vec![Joint {
                    position: [0; 3],
                    front: [0, -1, 0],
                    top: [0, 0, 1],
                    name: None,
                    pool: "minecraft:empty".into(),
                    target: "minecraft:empty".into(),
                    rollable: true,
                    placement: 0,
                    selection: 0,
                }],
            })),
            "minecraft:list_pool_element" => {
                let children = element["elements"].as_array().ok_or(Error::Field("list"))?;
                let mut items = children.iter();
                let first =
                    self.single(text(items.next().ok_or(Error::Field("list"))?, "location")?)?;
                let mut size = first.size;
                for child in items {
                    let shape = self.single(text(child, "location")?)?;
                    size = std::array::from_fn(|i| size[i].max(shape.size[i]));
                }
                // A list exposes only its first child's connectors.
                Ok(Arc::new(Shape {
                    size,
                    joints: first.joints.clone(),
                }))
            }
            _ => Err(Error::Field("element_type")),
        }
    }

    fn single(&mut self, id: &str) -> Result<Arc<Shape>, Error> {
        if let Some(shape) = self.shapes.get(id) {
            return Ok(Arc::clone(shape));
        }
        // This one stock entry refers to a missing resource. Vanilla's
        // getOrCreate yields a connectorless template. Keep its slot and
        // rotation draws rather than treating it as an empty pool element.
        if id == "minecraft:ancient_city/walls/intact_horizontal_wall_stairs_5" {
            return Ok(Arc::new(Shape {
                size: [1; 3],
                joints: Vec::new(),
            }));
        }
        let template = Template::load(self.data, self.registry, id)?;
        let mut joints = Vec::new();
        let palette = &template.palettes()[0];
        for block in template.blocks() {
            let Some(tag) = &block.nbt else {
                continue;
            };
            let state = self
                .registry
                .state(palette[block.palette_index])
                .ok_or(Error::Field("state"))?;
            if state.name() != "minecraft:jigsaw" {
                continue;
            }
            let orientation = state
                .properties()
                .find(|(k, _)| *k == "orientation")
                .ok_or(Error::Field("orientation"))?
                .1;
            let (front, top) = orientation
                .split_once('_')
                .ok_or(Error::Field("orientation"))?;
            let name = |k: &'static str| -> Result<String, Error> {
                let raw = tag.get(k).and_then(Tag::as_str).ok_or(Error::Field(k))?;
                Ok(if raw.contains(':') {
                    raw.into()
                } else {
                    format!("minecraft:{raw}")
                })
            };
            let front = direction(front)?;
            let rollable = match tag.get("joint").and_then(Tag::as_str) {
                Some("rollable") => true,
                Some("aligned") => false,
                _ => front[1] != 0,
            };
            joints.push(Joint {
                position: block.position,
                front,
                top: direction(top)?,
                name: Some(name("name")?),
                pool: name("pool")?,
                target: name("target")?,
                rollable,
                selection: tag
                    .get("selection_priority")
                    .and_then(Tag::as_int)
                    .unwrap_or(0),
                placement: tag
                    .get("placement_priority")
                    .and_then(Tag::as_int)
                    .unwrap_or(0),
            });
        }
        // Vanilla sorts all NBT-bearing blocks before collecting connectors.
        joints.sort_by_key(|j| {
            let [x, y, z] = j.position;
            (y, x, z)
        });
        let result = Arc::new(Shape {
            size: template.size(),
            joints,
        });
        self.shapes.insert(id.to_owned(), Arc::clone(&result));
        Ok(result)
    }
}

fn direction(name: &str) -> Result<Pos, Error> {
    Ok(match name {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "east" => [1, 0, 0],
        "west" => [-1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        _ => return Err(Error::Field("direction")),
    })
}

// The stock pool descriptors here use strings, records, lists of records
// and empty processor lists. Preserve the NBT element type on each list.
fn element_nbt(value: &Value) -> Result<Tag, Error> {
    match value {
        Value::String(s) => Ok(Tag::String(s.clone())),
        Value::Array(list) => {
            let kind = if list.is_empty() {
                TagType::End
            } else {
                TagType::Compound
            };
            Ok(Tag::List(
                kind,
                list.iter().map(element_nbt).collect::<Result<_, _>>()?,
            ))
        }
        Value::Object(record) => {
            let mut result = Compound::new();
            for (k, v) in record {
                result.insert(k.clone(), element_nbt(v)?);
            }
            Ok(Tag::Compound(result))
        }
        _ => Err(Error::Field("pool_element")),
    }
}
