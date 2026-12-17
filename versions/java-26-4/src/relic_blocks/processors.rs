//! Named processors for outposts, ancient cities and trail ruins.

use super::{BlockRegistry, DataPack, Error, OreWorld, text};
use crate::{
    decoration, feature_values, heightmaps,
    settlement_blocks::rules::{Apply, Rule},
    template_blocks::{Info, Prepared, Processor, Settings, archaeology},
};
use crabgen_data::blocks::StateId;
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{LegacyRandom, RandomSource, coordinate_seed};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Blocks = BTreeSet<StateId>;

#[derive(Debug)]
struct Rot {
    integrity: f32,
    blocks: Option<Blocks>,
}

#[derive(Debug)]
struct Cap {
    eligible: Blocks,
    replacement: StateId,
    table: String,
    limit: usize,
}

#[derive(Debug, Default)]
struct List {
    rot: Option<Rot>,
    rules: Vec<Rule>,
    protected: Blocks,
    caps: Vec<Cap>,
}

#[derive(Debug)]
pub(super) struct Processors {
    seed: i64,
    empty: List,
    named: BTreeMap<String, List>,
}

impl Processors {
    pub(super) fn load(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
    ) -> Result<Self, Error> {
        let mut named = BTreeMap::new();
        for name in [
            "outpost_rot",
            "ancient_city_start_degradation",
            "ancient_city_generic_degradation",
            "ancient_city_walls_degradation",
            "trail_ruins_houses_archaeology",
            "trail_ruins_roads_archaeology",
            "trail_ruins_tower_top_archaeology",
        ] {
            let raw = data
                .worldgen("processor_list", name)
                .map_err(decoration::Error::from)?;
            let list = List::parse(data, registry, &raw["processors"])?;
            named.insert(format!("minecraft:{name}"), list);
        }
        Ok(Self {
            seed,
            empty: List::default(),
            named,
        })
    }

    pub(super) fn bind(&self, piece: &mut Prepared, registry: &BlockRegistry) -> Result<(), Error> {
        for list in self.named.values() {
            let states = list
                .rules
                .iter()
                .map(|r| r.output)
                .chain(list.caps.iter().map(|r| r.replacement));
            for state in states {
                piece.bind(registry, state)?;
            }
        }
        Ok(())
    }

    fn list(&self, element: &Compound) -> Result<&List, Error> {
        match element.get("processors") {
            Some(Tag::String(id)) => self
                .named
                .get(id)
                .ok_or_else(|| Error::Processor(id.clone())),
            Some(Tag::Compound(tag))
                if tag
                    .get("processors")
                    .and_then(Tag::as_list)
                    .is_some_and(<[_]>::is_empty) =>
            {
                Ok(&self.empty)
            }
            _ => Err(Error::Field("relic processors")),
        }
    }
}

fn tag(data: &DataPack, registry: &BlockRegistry, id: &Value) -> Result<Blocks, Error> {
    let key = id
        .as_str()
        .and_then(|id| id.trim_start_matches('#').strip_prefix("minecraft:"))
        .ok_or(Error::Field("block tag"))?;
    heightmaps::tag(data, registry, key)
        .map_err(decoration::Error::from)?
        .into_iter()
        .map(|name| {
            registry
                .default_state(&name)
                .ok_or(Error::Field("tag block"))
        })
        .collect()
}

impl List {
    fn parse(data: &DataPack, registry: &BlockRegistry, steps: &Value) -> Result<Self, Error> {
        let mut list = Self::default();
        let steps = steps.as_array().ok_or(Error::Field("processors"))?;
        for (index, step) in steps.iter().enumerate() {
            match step["processor_type"].as_str() {
                Some("minecraft:block_rot") if index == 0 => {
                    let integrity = step["integrity"]
                        .as_number()
                        .and_then(|p| p.to_string().parse::<f32>().ok())
                        .filter(|p| (0.0..=1.0).contains(p))
                        .ok_or(Error::Field("integrity"))?;
                    let blocks = step
                        .get("rottable_blocks")
                        .map(|id| tag(data, registry, id))
                        .transpose()?;
                    list.rot = Some(Rot { integrity, blocks });
                }
                Some("minecraft:rule") if index == usize::from(list.rot.is_some()) => {
                    list.rules = step["rules"]
                        .as_array()
                        .ok_or(Error::Field("rules"))?
                        .iter()
                        .map(|rule| Rule::parse(data, registry, rule))
                        .collect::<Result<_, _>>()?;
                }
                Some("minecraft:protected_blocks")
                    if index + 1 == steps.len() && list.caps.is_empty() =>
                {
                    list.protected = tag(data, registry, &step["value"])?;
                }
                Some("minecraft:capped") if list.rot.is_none() => {
                    list.caps.push(Cap::parse(data, registry, step)?);
                }
                _ => return Err(Error::Processor(step["processor_type"].to_string())),
            }
        }
        Ok(list)
    }
}

impl Cap {
    fn parse(data: &DataPack, registry: &BlockRegistry, step: &Value) -> Result<Self, Error> {
        let delegate = &step["delegate"];
        let Some([rule]) = delegate["rules"].as_array().map(Vec::as_slice) else {
            return Err(Error::Field("archaeology delegate"));
        };
        let modifier = &rule["block_entity_modifier"];
        if delegate["processor_type"] != "minecraft:rule"
            || rule["input_predicate"]["predicate_type"] != "minecraft:tag_match"
            || rule["location_predicate"]["predicate_type"] != "minecraft:always_true"
            || rule.get("position_predicate").is_some()
            || modifier["type"] != "minecraft:append_loot"
            || rule["output_state"] != "minecraft:suspicious_gravel"
        {
            return Err(Error::Field("archaeology rule"));
        }
        Ok(Self {
            eligible: tag(data, registry, &rule["input_predicate"]["tag"])?,
            replacement: feature_values::state(registry, &rule["output_state"])?,
            table: modifier["loot_table"]
                .as_str()
                .ok_or(Error::Field("loot_table"))?
                .to_owned(),
            limit: step["limit"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(Error::Field("limit"))?,
        })
    }
}

pub(super) struct Pipeline<'a> {
    seed: i64,
    list: &'a List,
    template: &'a Prepared,
    apply: Apply<'a>,
    gravity: bool,
}

impl<'a> Pipeline<'a> {
    pub(super) fn new(
        lists: &'a Processors,
        template: &'a Prepared,
        element: &Compound,
    ) -> Result<Self, Error> {
        let list = lists.list(element)?;
        let gravity = match text(element, "projection")? {
            "terrain_matching" if list.caps.is_empty() && list.protected.is_empty() => true,
            "rigid" => false,
            _ => return Err(Error::Field("relic projection")),
        };
        Ok(Self {
            seed: lists.seed,
            list,
            template,
            apply: Apply::for_piece(template, &list.rules, gravity),
            gravity,
        })
    }
}

impl<W: OreWorld> Processor<W> for Pipeline<'_> {
    fn entire_piece(&self) -> bool {
        self.gravity || !self.list.caps.is_empty()
    }

    fn process(
        &mut self,
        world: &W,
        settings: &Settings,
        original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        if let Some(rot) = &self.list.rot {
            let default = self.template.state_info(current.state)?.default;
            let [x, y, z] = current.at;
            if rot.blocks.as_ref().is_none_or(|tag| tag.contains(&default))
                && LegacyRandom::new(coordinate_seed(x, y, z)).next_float() > rot.integrity
            {
                return Ok(false);
            }
        }
        if !self.apply.process(world, settings, original, current)? {
            return Ok(false);
        }
        if self.list.protected.is_empty() {
            return Ok(true);
        }
        let live = world
            .block(current.at)
            .ok_or(decoration::Error::MissingBlock(current.at))?;
        Ok(!self
            .list
            .protected
            .contains(&self.template.state_info(live)?.default))
    }

    fn finish(
        &mut self,
        _: &W,
        settings: &Settings,
        _: &[Info],
        current: &mut Vec<Info>,
    ) -> Result<(), Error> {
        for cap in &self.list.caps {
            archaeology::capped(
                settings,
                current,
                self.seed,
                cap.limit,
                cap.replacement,
                &cap.table,
                |state| {
                    Ok(cap
                        .eligible
                        .contains(&self.template.state_info(state)?.default))
                },
            )?;
        }
        Ok(())
    }
}
