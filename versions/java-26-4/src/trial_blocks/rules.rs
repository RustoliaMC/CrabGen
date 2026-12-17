//! Rule processor followed by live protected-block rejection.

use super::{
    BlockRegistry, Compound, DataPack, Error, OreWorld, Prepared, Processor, Settings, Tag,
    decoration,
};
use crate::{feature_values, heightmaps, template_blocks::Info};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{LegacyRandom, RandomSource, coordinate_seed};
use serde_json::Value;
use std::collections::BTreeSet;

const LIST: &str = "minecraft:trial_chambers_copper_bulb_degradation";

pub(super) fn enabled(elem: &Compound) -> Result<bool, Error> {
    match elem.get("processors") {
        Some(Tag::String(id)) if id == LIST => Ok(true),
        Some(Tag::String(id)) => Err(Error::Processor(id.clone())),
        Some(Tag::Compound(inline))
            if inline
                .get("processors")
                .and_then(Tag::as_list)
                .is_some_and(<[_]>::is_empty) =>
        {
            Ok(false)
        }
        _ => Err(Error::Field("trial processors")),
    }
}

#[derive(Debug)]
pub(super) struct Rules {
    bulb: StateId,
    outcomes: Vec<(f32, StateId)>,
    protected: BTreeSet<StateId>,
}

impl Rules {
    pub(super) fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let raw = data
            .worldgen("processor_list", LIST)
            .map_err(decoration::Error::from)?;
        let Some([rules, check]) = raw["processors"].as_array().map(Vec::as_slice) else {
            return Err(Error::Processor(LIST.into()));
        };
        if rules["processor_type"] != "minecraft:rule"
            || check["processor_type"] != "minecraft:protected_blocks"
            || check["value"] != "#minecraft:features_cannot_replace"
        {
            return Err(Error::Processor(LIST.into()));
        }
        let outcomes = rules["rules"]
            .as_array()
            .ok_or(Error::Field("rules"))?
            .iter()
            .map(|rule| outcome(registry, rule))
            .collect::<Result<_, _>>()?;
        let state = |name: &str| {
            registry
                .default_state(name)
                .ok_or(Error::Field("trial rule block"))
        };
        let protected = heightmaps::tag(data, registry, "features_cannot_replace")
            .map_err(decoration::Error::from)?
            .into_iter()
            .map(|name| state(&name))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            bulb: state("waxed_copper_bulb")?,
            outcomes,
            protected,
        })
    }

    pub(super) fn bind(
        &self,
        template: &mut Prepared,
        registry: &BlockRegistry,
    ) -> Result<(), Error> {
        for &(_, output) in &self.outcomes {
            template.bind(registry, output)?;
        }
        Ok(())
    }

    pub(super) fn processor<'a, W: OreWorld>(
        &'a self,
        template: &'a Prepared,
    ) -> impl Processor<W> {
        Apply {
            rules: self,
            template,
        }
    }
}

fn outcome(registry: &BlockRegistry, rule: &Value) -> Result<(f32, StateId), Error> {
    let input = &rule["input_predicate"];
    if input["block"] != "minecraft:waxed_copper_bulb"
        || input["predicate_type"] != "minecraft:random_block_match"
        || rule["location_predicate"]["predicate_type"] != "minecraft:always_true"
        || rule.get("position_predicate").is_some()
        || rule.get("block_entity_modifier").is_some()
    {
        return Err(Error::Processor(LIST.into()));
    }
    let chance = input["probability"]
        .as_number()
        .and_then(|n| n.to_string().parse::<f32>().ok())
        .filter(|p| (0.0..=1.0).contains(p))
        .ok_or(Error::Field("probability"))?;
    Ok((
        chance,
        feature_values::state(registry, &rule["output_state"])?,
    ))
}

struct Apply<'a> {
    rules: &'a Rules,
    template: &'a Prepared,
}

impl<W: OreWorld> Processor<W> for Apply<'_> {
    fn process(
        &mut self,
        world: &W,
        _: &Settings,
        _: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        if self.template.state_info(current.state)?.default == self.rules.bulb {
            let [x, y, z] = current.at;
            let mut random = LegacyRandom::new(coordinate_seed(x, y, z));
            for &(chance, output) in &self.rules.outcomes {
                if random.next_float() < chance {
                    current.state = output;
                    break;
                }
            }
        }
        let live = world
            .block(current.at)
            .ok_or(decoration::Error::MissingBlock(current.at))?;
        Ok(!self
            .rules
            .protected
            .contains(&self.template.state_info(live)?.default))
    }
}
