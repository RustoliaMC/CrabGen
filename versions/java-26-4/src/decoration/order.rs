//! Compile the feature precedence graph and the separate structure slots.

use super::{Decoration, Error, Kind, STEPS, Slot};
use crabgen_data::DataPack;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Step ordinal followed by the feature's first encounter across all biomes.
/// The order of these keys also breaks ties in the stock depth-first walk.
type Key = (usize, usize);

#[derive(Debug, Default)]
struct Graph {
    encountered: BTreeMap<String, usize>,
    vertices: BTreeMap<Key, Vertex>,
}

#[derive(Debug)]
struct Vertex {
    id: String,
    biomes: u64,
    next: BTreeSet<Key>,
}

impl Graph {
    fn add(
        &mut self,
        step: usize,
        id: &str,
        mask: u64,
        previous: Option<Key>,
    ) -> Result<Key, Error> {
        let next = self.encountered.len();
        let rank = *self.encountered.entry(id.to_owned()).or_insert(next);
        let key = (step, rank);
        let vertex = self.vertices.entry(key).or_insert_with(|| Vertex {
            id: id.to_owned(),
            biomes: 0,
            next: BTreeSet::new(),
        });
        vertex.biomes |= mask;
        if let Some(parent) = previous {
            self.vertices
                .get_mut(&parent)
                .ok_or(Error::Field("predecessor"))?
                .next
                .insert(key);
        }
        Ok(key)
    }

    fn biome(&mut self, steps: &Value, mask: u64) -> Result<(), Error> {
        let steps = steps
            .as_array()
            .filter(|s| s.len() <= STEPS.len())
            .ok_or(Error::Field("features"))?;
        // Preserve the edge from the last feature in one step to the first
        // feature in the next nonempty step of this biome.
        let mut previous = None;
        for (step, list) in steps.iter().enumerate() {
            for name in list.as_array().ok_or(Error::Field("feature list"))? {
                let id = name.as_str().ok_or(Error::Field("placed feature"))?;
                previous = Some(self.add(step, id, mask, previous)?);
            }
        }
        Ok(())
    }

    fn sorted(&self) -> Result<Vec<(usize, &Vertex)>, Error> {
        let mut active = BTreeSet::new();
        let mut complete = BTreeSet::new();
        let mut order = Vec::with_capacity(self.vertices.len());
        let mut stack = Vec::new();
        for &start in self.vertices.keys() {
            stack.push((start, false));
            while let Some((key, leaving)) = stack.pop() {
                if complete.contains(&key) {
                    continue;
                }
                let vertex = self
                    .vertices
                    .get(&key)
                    .ok_or(Error::Field("feature edge"))?;
                if leaving {
                    active.remove(&key);
                    complete.insert(key);
                    order.push((key.0, vertex));
                } else {
                    if !active.insert(key) {
                        return Err(Error::Cycle(vertex.id.clone()));
                    }
                    stack.push((key, true));
                    // Reverse the push order so the smallest child runs first.
                    stack.extend(vertex.next.iter().rev().map(|&child| (child, false)));
                }
            }
        }
        order.reverse();
        Ok(order)
    }
}

fn keys<'a>(data: &'a DataPack, prefix: &'a str) -> impl Iterator<Item = String> + 'a {
    data.paths().filter_map(move |path| {
        let key = path.strip_prefix(prefix)?.strip_suffix(".json")?;
        Some(format!("minecraft:{key}"))
    })
}

fn structures(data: &DataPack) -> Result<[Vec<String>; STEPS.len()], Error> {
    let mut slots = std::array::from_fn(|_| Vec::new());
    // The stock registry visits every structure definition in resource
    // order, including structures with no starts in this dimension.
    for name in keys(data, "data/minecraft/worldgen/structure/") {
        let info = data.worldgen("structure", &name)?;
        let step = info["step"].as_str().ok_or(Error::Field("step"))?;
        let index = STEPS
            .iter()
            .position(|s| *s == step)
            .ok_or(Error::Field("step"))?;
        slots[index].push(name);
    }
    Ok(slots)
}

impl Decoration {
    /// Compile the normal Overworld's structure slots and global placed
    /// feature order. Either verified 26.4 data cache profile is sufficient.
    ///
    /// # Errors
    ///
    /// Rejects unresolved IDs, malformed entries or cyclic precedence rules.
    pub fn overworld(data: &DataPack) -> Result<Self, Error> {
        Self::profile(data, "is_overworld")
    }

    pub(crate) fn nether(data: &DataPack) -> Result<Self, Error> {
        Self::profile(data, "is_nether")
    }

    pub(super) fn end(data: &DataPack) -> Result<Self, Error> {
        Self::profile(data, "is_end")
    }

    fn profile(data: &DataPack, tag: &'static str) -> Result<Self, Error> {
        let mut masks: BTreeMap<_, _> = keys(data, "data/minecraft/worldgen/biome/")
            .map(|name| (name, 0_u64))
            .collect();
        // In this pinned version the tag lists the exact first-occurrence
        // order of the climate report, including its otherwise rare biomes.
        let table = data.json(&format!("data/minecraft/tags/worldgen/biome/{tag}.json"))?;
        let biomes = table["values"]
            .as_array()
            .filter(|list| (1..=64).contains(&list.len()))
            .ok_or(Error::Field(tag))?;
        let mut graph = Graph::default();
        for (index, name) in biomes.iter().enumerate() {
            let id = name.as_str().ok_or(Error::Field("biome"))?;
            let bit = masks
                .get_mut(id)
                .ok_or_else(|| Error::Biome(id.to_owned()))?;
            if *bit != 0 {
                return Err(Error::Field("duplicate biome"));
            }
            *bit = 1 << index;
            let biome = data.worldgen("biome", id)?;
            graph.biome(&biome["features"], *bit)?;
        }
        let registered: BTreeSet<_> =
            keys(data, "data/minecraft/worldgen/placed_feature/").collect();
        if let Some(id) = graph
            .encountered
            .keys()
            .find(|id| !registered.contains(*id))
        {
            return Err(Error::Feature(id.clone()));
        }
        let ordered = graph.sorted()?;
        let mut slots = Vec::new();
        for (ordinal, group) in structures(data)?.into_iter().enumerate() {
            let step = u8::try_from(ordinal).map_err(|_| Error::Field("step"))?;
            for (i, id) in group.into_iter().enumerate() {
                slots.push(Slot {
                    step,
                    kind: Kind::Structure,
                    index: u16::try_from(i).map_err(|_| Error::Field("structure index"))?,
                    biomes: 0,
                    id,
                });
            }
            let features = ordered.iter().filter(|(n, _)| *n == ordinal);
            for (i, (_, vertex)) in features.enumerate() {
                slots.push(Slot {
                    step,
                    kind: Kind::Feature,
                    index: u16::try_from(i).map_err(|_| Error::Field("feature index"))?,
                    biomes: vertex.biomes,
                    id: vertex.id.clone(),
                });
            }
        }
        Ok(Self { masks, slots })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn precedence_respects_shared_features_and_first_encounter_order() {
        let mut graph = Graph::default();
        graph.biome(&json!([["a", "c"], [], ["d"]]), 1).unwrap();
        graph.biome(&json!([["b", "c"], [], ["e"]]), 2).unwrap();
        let order: Vec<_> = graph
            .sorted()
            .unwrap()
            .into_iter()
            .map(|(step, node)| (step, node.id.as_str(), node.biomes))
            .collect();
        assert_eq!(
            order,
            [
                (0, "b", 2),
                (0, "a", 1),
                (0, "c", 3),
                (2, "e", 2),
                (2, "d", 1)
            ]
        );
    }

    #[test]
    fn conflicting_sequences_are_rejected() {
        let mut graph = Graph::default();
        graph.biome(&json!([["a", "b"]]), 1).unwrap();
        graph.biome(&json!([["b", "a"]]), 2).unwrap();
        assert!(matches!(graph.sorted(), Err(Error::Cycle(_))));
    }
}
