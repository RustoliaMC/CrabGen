//! Pointwise bastion degradation rules. The stream restarts at every block.
use crate::{
    feature_values,
    ores::OreWorld,
    template_blocks::{Error, Info, Prepared, Processor, Settings},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{LegacyRandom, RandomSource, coordinate_seed};
use serde_json::Value;

#[derive(Debug)]
enum Match {
    Random(StateId, f32),
    Height,
}

#[derive(Debug)]
pub(super) struct Rule {
    test: Match,
    pub output: StateId,
}

impl Rule {
    pub(super) fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        id: &str,
    ) -> Result<Vec<Self>, Error> {
        let data = data
            .worldgen("processor_list", id)
            .map_err(crate::decoration::Error::from)?;
        let Some([processor]) = data["processors"].as_array().map(Vec::as_slice) else {
            return Err(Error::Processor(id.into()));
        };
        if processor["processor_type"] != "minecraft:rule" {
            return Err(Error::Processor(id.into()));
        }
        processor["rules"]
            .as_array()
            .ok_or(Error::Field("rules"))?
            .iter()
            .map(|row| Self::parse(blocks, row))
            .collect()
    }

    fn parse(blocks: &BlockRegistry, row: &Value) -> Result<Self, Error> {
        if row["location_predicate"]["predicate_type"] != "minecraft:always_true"
            || row.get("block_entity_modifier").is_some()
        {
            return Err(Error::Field("bastion location predicate"));
        }
        let input = &row["input_predicate"];
        let test = match (
            input["predicate_type"].as_str(),
            row.get("position_predicate"),
        ) {
            (Some("minecraft:random_block_match"), None) => {
                let chance = input["probability"]
                    .as_number()
                    .and_then(|v| v.to_string().parse::<f32>().ok())
                    .filter(|p| (0.0..=1.0).contains(p))
                    .ok_or(Error::Field("probability"))?;
                Match::Random(feature_values::state(blocks, &input["block"])?, chance)
            }
            (Some("minecraft:always_true"), Some(pos))
                if pos
                    == &serde_json::json!({
                        "predicate_type":"minecraft:axis_aligned_linear_pos",
                        "max_chance":0.05, "max_dist":100
                    }) =>
            {
                Match::Height
            }
            _ => return Err(Error::Field("bastion input predicate")),
        };
        Ok(Self {
            test,
            output: feature_values::state(blocks, &row["output_state"])?,
        })
    }
}

pub(super) struct Degradation<'a> {
    pub template: &'a Prepared,
    pub rules: &'a [Rule],
    pub pivot_y: i32,
}

impl<W: OreWorld> Processor<W> for Degradation<'_> {
    fn process(
        &mut self,
        _world: &W,
        _settings: &Settings,
        _original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        let [x, y, z] = current.at;
        let mut random = LegacyRandom::new(coordinate_seed(x, y, z));
        let default = self.template.state_info(current.state)?.default;
        for rule in self.rules {
            let hit = match rule.test {
                Match::Random(state, chance) => default == state && random.next_float() < chance,
                Match::Height => {
                    // The stock high rampart's axis defaults to Y. Vanilla's
                    // position test includes equality at the sampled chance.
                    let distance = u16::try_from(y.abs_diff(self.pivot_y).min(100))
                        .map_err(|_| Error::Field("rampart distance"))?;
                    random.next_float() <= 0.05 * (f32::from(distance) / 100.0)
                }
            };
            if hit {
                current.state = rule.output;
                break;
            }
        }
        Ok(true)
    }
}
