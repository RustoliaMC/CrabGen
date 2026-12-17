//! Clipped single-pool templates, including air, connectors and residents.
use super::rules::{Degradation, Rule};
use super::{Error, Resident, region_random};
use crate::{
    nether,
    nether_features::Window,
    ores::OreWorld,
    pieces::{self, Generated},
    spawn_traits::Difficulty,
    template_blocks::{
        self, Effect, Ignore,
        pool::{self, Resource, text},
    },
    template_entities,
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;
type PlacementError = template_blocks::Error;
const ID: &str = "minecraft:bastion_remnant";

/// Prepared bastion templates and transformation rules for one seeded Nether.
#[derive(Debug)]
pub struct BastionBlocks<'a> {
    difficulty: Difficulty,
    seed: i64,
    registry: &'a BlockRegistry,
    templates: BTreeMap<String, Resource>,
    rules: BTreeMap<String, Vec<Rule>>,
    ignore: Ignore,
}

impl<'a> BastionBlocks<'a> {
    /// Precompute orientation mappings for each template's possible outputs.
    ///
    /// # Errors
    ///
    /// Rejects missing or unsupported palettes, pools and processor lists.
    pub fn new(data: &DataPack, terrain: &'a nether::Terrain) -> Result<Self, Error> {
        let registry = terrain.blocks();
        let mut templates = pool::resources(data, registry, &["bastion/"])?;
        let ignore = Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?;
        let mut rules = BTreeMap::new();
        for id in data.paths().filter_map(|path| {
            let id = path
                .strip_prefix("data/minecraft/worldgen/template_pool/")?
                .strip_suffix(".json")?;
            id.starts_with("bastion/").then_some(id)
        }) {
            let pool = data.worldgen("template_pool", id)?;
            for rule in pool["elements"]
                .as_array()
                .ok_or(PlacementError::Field("elements"))?
            {
                let elem = &rule["element"];
                let Some(id) = elem["processors"].as_str() else {
                    continue;
                };
                let name = elem["location"]
                    .as_str()
                    .ok_or(PlacementError::Field("location"))?;
                let target = templates
                    .get_mut(name)
                    .ok_or_else(|| PlacementError::MissingTemplate(name.into()))?;
                let entries = match rules.entry(id.to_owned()) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(Rule::load(data, registry, id)?)
                    }
                    std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
                };
                for row in entries {
                    target.template.bind(registry, row.output)?;
                }
            }
        }
        Ok(Self {
            difficulty: Difficulty::default(),
            seed: terrain.seed(),
            registry,
            templates,
            rules,
            ignore,
        })
    }

    /// Set the initial world difficulty for residents of linked bastions.
    #[must_use]
    pub fn with_difficulty(mut self, difficulty: Difficulty) -> Self {
        self.difficulty = difficulty;
        self
    }

    /// Run one bastion start in the target chunk. Preserve the decoration
    /// stream and handle template effects immediately in placement order.
    ///
    /// # Errors
    ///
    /// Propagates malformed pieces, unavailable world data and failed callbacks.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), PlacementError>,
    ) -> Result<(), PlacementError> {
        if start.structure() != ID {
            return Err(PlacementError::Field("bastion start"));
        }
        // The pivot passed to all processors is the first piece's lower center.
        let pivot_y = match start.children().first().and_then(|tag| tag.get("BB")) {
            Some(Tag::IntArray(bounds)) if bounds.len() == 6 => bounds[1],
            _ => return Err(PlacementError::Field("bastion bounds")),
        };
        pool::visit(
            world,
            chunk,
            start,
            random,
            |world, elem, settings, random| {
                if text(elem, "element_type")? != "minecraft:single_pool_element"
                    || text(elem, "projection")? != "rigid"
                {
                    return Err(PlacementError::Field("bastion pool"));
                }
                let id = text(elem, "location")?;
                let resource = self
                    .templates
                    .get(id)
                    .ok_or_else(|| PlacementError::MissingTemplate(id.into()))?;
                let rules = self.rules_for(elem)?;
                let mut apply = Degradation {
                    template: &resource.template,
                    rules,
                    pivot_y,
                };
                resource.template.place_inner(
                    world,
                    settings,
                    random,
                    &mut [&mut &self.ignore, &mut &resource.connectors, &mut apply],
                    &mut sink,
                    true,
                )
            },
            |_, _, _, _| Err(PlacementError::Field("bastion feature")),
        )
    }

    fn rules_for(&self, elem: &Compound) -> Result<&[Rule], PlacementError> {
        match elem.get("processors") {
            Some(Tag::String(id)) => self
                .rules
                .get(id)
                .map(Vec::as_slice)
                .ok_or_else(|| PlacementError::Processor(id.clone())),
            Some(Tag::Compound(raw))
                if raw
                    .get("processors")
                    .and_then(Tag::as_list)
                    .is_some_and(<[_]>::is_empty) =>
            {
                Ok(&[])
            }
            _ => Err(PlacementError::Field("bastion processors")),
        }
    }

    /// Place all linked bastions during their Nether structure slot. The
    /// callback receives finalized residents in order for entity storage.
    ///
    /// # Errors
    ///
    /// A placement error can leave earlier writes and callbacks in effect.
    pub fn place_linked(
        &self,
        world: &mut Window<'_>,
        starts: &[Generated],
        random: &mut Random,
        mut sink: impl FnMut(Resident),
    ) -> Result<bool, Error> {
        let chunk = world.center();
        let mut region = region_random(self.seed, chunk);
        let linked = pieces::linked(chunk, starts, ID);
        for &start in &linked {
            self.place_with(world, chunk, start, random, |world, effect| {
                match effect {
                    Effect::BlockEntity { at, state, nbt } => {
                        world.set_block_entity(at, block(self.registry, at, state, *nbt)?)?;
                    }
                    Effect::Changed(_) => {}
                    Effect::PoolEntity {
                        nbt,
                        finalize: true,
                        ..
                    } => {
                        if self.difficulty.allows(text(&nbt, "id")?) {
                            sink(Resident::finalize_at(&nbt, &mut region, self.difficulty)?);
                        }
                    }
                    _ => return Err(PlacementError::Field("bastion effect")),
                }
                Ok(())
            })?;
        }
        Ok(!linked.is_empty())
    }
}

pub(super) fn block(
    registry: &BlockRegistry,
    at: [i32; 3],
    state: StateId,
    mut nbt: Compound,
) -> Result<Compound, PlacementError> {
    if nbt.get("id").and_then(Tag::as_str) == Some("minecraft:mob_spawner")
        && Some(state) == registry.default_state("spawner")
    {
        // The template includes the magma cube weighted pool and delay zero.
        nbt.insert("components".into(), Tag::Compound(Compound::new()));
        for (key, value) in ["x", "y", "z"].into_iter().zip(at) {
            nbt.insert(key.into(), Tag::Int(value));
        }
        return Ok(nbt);
    }
    template_entities::block(registry, at, state, Some(nbt))?
        .ok_or(PlacementError::Field("bastion block entity"))
}
