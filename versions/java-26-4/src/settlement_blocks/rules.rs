//! Legacy village rules, followed by terrain projection before air removal.

use super::{
    BlockRegistry, Compound, DataPack, Error, HeightSource, OreWorld, Prepared, Settings,
    decoration,
};
use crate::{
    feature_values, heightmaps,
    template_blocks::{Info, Processor},
};
use crabgen_data::blocks::StateId;
use crabgen_nbt::Tag;
use crabgen_worldgen::random::{LegacyRandom, RandomSource, coordinate_seed};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
enum Input {
    Block(StateId),
    Random(StateId, f32),
    State(StateId),
    Tag(BTreeSet<StateId>),
}

impl Input {
    fn parse(data: &DataPack, registry: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let block = || feature_values::state(registry, &raw["block"]);
        match raw["predicate_type"].as_str() {
            Some("minecraft:block_match") => Ok(Self::Block(block()?)),
            Some("minecraft:random_block_match") => {
                let probability = raw["probability"]
                    .as_number()
                    .and_then(|n| n.to_string().parse::<f32>().ok())
                    .filter(|p| (0.0..=1.0).contains(p))
                    .ok_or(Error::Field("probability"))?;
                Ok(Self::Random(block()?, probability))
            }
            Some("minecraft:blockstate_match") => Ok(Self::State(feature_values::state(
                registry,
                &raw["block_state"],
            )?)),
            Some("minecraft:tag_match") => {
                let id = raw["tag"]
                    .as_str()
                    .and_then(|v| v.strip_prefix("minecraft:"))
                    .ok_or(Error::Field("tag"))?;
                let states = heightmaps::tag(data, registry, id)
                    .map_err(decoration::Error::from)?
                    .into_iter()
                    .map(|name| {
                        registry
                            .default_state(&name)
                            .ok_or(Error::Field("tag block"))
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Self::Tag(states))
            }
            _ => Err(Error::Field("input_predicate")),
        }
    }

    fn matches(&self, state: StateId, default: StateId, random: &mut LegacyRandom) -> bool {
        match self {
            Self::Block(id) => *id == default,
            Self::Random(id, chance) => *id == default && random.next_float() < *chance,
            Self::State(id) => *id == state,
            Self::Tag(states) => states.contains(&default),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Rule {
    input: Input,
    location: Option<StateId>,
    pub(crate) output: StateId,
}

impl Rule {
    pub(crate) fn parse(
        data: &DataPack,
        registry: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        if raw.get("position_predicate").is_some() || raw.get("block_entity_modifier").is_some() {
            return Err(Error::Field("village rule"));
        }
        let location = &raw["location_predicate"];
        let check = match location["predicate_type"].as_str() {
            Some("minecraft:always_true") => None,
            Some("minecraft:block_match") => {
                Some(feature_values::state(registry, &location["block"])?)
            }
            _ => return Err(Error::Field("location_predicate")),
        };
        Ok(Self {
            input: Input::parse(data, registry, &raw["input_predicate"])?,
            location: check,
            output: feature_values::state(registry, &raw["output_state"])?,
        })
    }
}

#[derive(Debug)]
pub(super) struct Rules {
    named: BTreeMap<String, Vec<Rule>>,
}

impl Rules {
    pub(super) fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let mut named = BTreeMap::new();
        for id in data.paths().filter_map(|path| {
            let id = path
                .strip_prefix("data/minecraft/worldgen/processor_list/")?
                .strip_suffix(".json")?;
            ["street_", "mossify_", "farm_", "zombie_"]
                .iter()
                .any(|p| id.starts_with(p))
                .then_some(id)
        }) {
            let raw = data
                .worldgen("processor_list", id)
                .map_err(decoration::Error::from)?;
            let Some([config]) = raw["processors"].as_array().map(Vec::as_slice) else {
                return Err(Error::Processor(id.into()));
            };
            if config["processor_type"] != "minecraft:rule" {
                return Err(Error::Processor(id.into()));
            }
            let entries = config["rules"]
                .as_array()
                .ok_or(Error::Field("rules"))?
                .iter()
                .map(|item| Rule::parse(data, registry, item))
                .collect::<Result<_, _>>()?;
            named.insert(format!("minecraft:{id}"), entries);
        }
        Ok(Self { named })
    }

    pub(super) fn bind(
        &self,
        data: &DataPack,
        templates: &mut BTreeMap<String, super::Resource>,
        registry: &BlockRegistry,
    ) -> Result<(), Error> {
        // A layout can use only the processors associated with this
        // template in its pools. Avoid preparing all rules for every house.
        for id in data.paths().filter_map(|path| {
            let id = path
                .strip_prefix("data/minecraft/worldgen/template_pool/")?
                .strip_suffix(".json")?;
            id.starts_with("village/").then_some(id)
        }) {
            let pool = data
                .worldgen("template_pool", id)
                .map_err(decoration::Error::from)?;
            for item in pool["elements"]
                .as_array()
                .ok_or(Error::Field("elements"))?
            {
                let element = &item["element"];
                let Some(list) = element["processors"].as_str() else {
                    continue;
                };
                let id = element["location"]
                    .as_str()
                    .ok_or(Error::Field("location"))?;
                let target = templates
                    .get_mut(id)
                    .ok_or_else(|| Error::MissingTemplate(id.into()))?;
                for rule in self
                    .named
                    .get(list)
                    .ok_or_else(|| Error::Processor(list.into()))?
                {
                    target.template.bind(registry, rule.output)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) struct Apply<'a> {
    template: &'a Prepared,
    entries: &'a [Rule],
    gravity: bool,
}

impl<'a> Apply<'a> {
    pub(crate) fn for_piece(template: &'a Prepared, entries: &'a [Rule], gravity: bool) -> Self {
        Self {
            template,
            entries,
            gravity,
        }
    }
    pub(super) fn new(
        rules: &'a Rules,
        template: &'a Prepared,
        element: &Compound,
        gravity: bool,
    ) -> Result<Self, Error> {
        let entries: &[Rule] = match element.get("processors") {
            Some(Tag::String(id)) => rules
                .named
                .get(id)
                .ok_or_else(|| Error::Processor(id.clone()))?,
            Some(Tag::Compound(tag))
                if tag
                    .get("processors")
                    .and_then(Tag::as_list)
                    .is_some_and(<[_]>::is_empty) =>
            {
                &[]
            }
            _ => return Err(Error::Field("settlement processors")),
        };
        Ok(Self::for_piece(template, entries, gravity))
    }

    fn replace(&self, world: &impl OreWorld, current: &mut Info) -> Result<(), Error> {
        let [x, y, z] = current.at;
        let mut random = LegacyRandom::new(coordinate_seed(x, y, z));
        let default = self.template.state_info(current.state)?.default;
        for entry in self.entries {
            if !entry.input.matches(current.state, default, &mut random) {
                continue;
            }
            if let Some(expected) = entry.location {
                let live = world
                    .block(current.at)
                    .ok_or(decoration::Error::MissingBlock(current.at))?;
                if self.template.state_info(live)?.default != expected {
                    continue;
                }
            }
            current.state = entry.output;
            break;
        }
        Ok(())
    }
}

impl<W: OreWorld> Processor<W> for Apply<'_> {
    fn entire_piece(&self) -> bool {
        self.gravity
    }

    fn process(
        &mut self,
        world: &W,
        settings: &Settings,
        original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        let [x, _, z] = current.at;
        // Projection can move a block across the vertical clip only. These
        // pointwise processors have no shared random stream or finish pass.
        if self.gravity
            && let Some(clip) = settings.clip
            && (!(clip.min[0]..=clip.max[0]).contains(&x)
                || !(clip.min[2]..=clip.max[2]).contains(&z))
        {
            return Ok(false);
        }
        if !self.entries.is_empty() {
            self.replace(world, current)?;
        }
        if self.gravity {
            let source = HeightSource::WorldSurfaceWg;
            let height = world
                .height(source, [x, z])
                .filter(|h| (-64..=320).contains(h))
                .ok_or(decoration::Error::MissingHeight(source, [x, z]))?;
            current.at[1] = (height - 1)
                .checked_add(original.at[1])
                .ok_or(Error::Field("projected height"))?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmatched_blocks_do_not_consume_probability_draws() {
        let state = StateId::new(11);
        let default = StateId::new(10);
        let mut random = LegacyRandom::new(321);
        let mut baseline = random.clone();
        assert!(!Input::Random(state, 1.0).matches(state, default, &mut random));
        let threshold = baseline.next_float();
        assert!(!Input::Random(default, threshold).matches(state, default, &mut random));
        assert_eq!(random.next_long(), baseline.next_long());
    }

    #[test]
    fn only_state_matches_require_identical_properties() {
        let state = StateId::new(11);
        let default = StateId::new(10);
        let mut rng = LegacyRandom::new(0);
        assert!(!Input::State(default).matches(state, default, &mut rng));
        assert!(Input::State(state).matches(state, default, &mut rng));
        assert!(Input::Block(default).matches(state, default, &mut rng));
        assert!(Input::Tag(BTreeSet::from([default])).matches(state, default, &mut rng));
    }
}
