//! Trial chamber aliases use a separate positional legacy stream.

use super::{Error, LegacyRandom, Pos, RandomSource, number, text};
use crate::random::PositionalRandom;
use serde_json::Value;
use std::collections::BTreeMap;

type Group = Vec<(String, String)>;

#[derive(Debug)]
struct Choice {
    total: i32,
    groups: Vec<(i32, Group)>,
}

#[derive(Debug, Default)]
pub(super) struct Aliases(Vec<Choice>);

impl Aliases {
    pub(super) fn load(rule: &Value) -> Result<Self, Error> {
        let Some(values) = rule.get("pool_aliases") else {
            return Ok(Self::default());
        };
        let mut choices = Vec::new();
        for alias in values.as_array().ok_or(Error::Field("pool_aliases"))? {
            let targets = match text(alias, "type")? {
                "minecraft:random_group" => &alias["groups"],
                "minecraft:random" => &alias["targets"],
                _ => return Err(Error::Field("alias type")),
            };
            let mut groups = Vec::new();
            let mut total = 0_i32;
            for entry in targets.as_array().ok_or(Error::Field("targets"))? {
                let weight = number(entry, "weight")?;
                if weight <= 0 {
                    return Err(Error::Field("weight"));
                }
                total = total.checked_add(weight).ok_or(Error::Field("weight"))?;
                let mut mappings = Vec::new();
                if let Some(group) = entry["data"].as_array() {
                    for direct in group {
                        if text(direct, "type")? != "minecraft:direct" {
                            return Err(Error::Field("direct"));
                        }
                        mappings.push((
                            text(direct, "alias")?.into(),
                            text(direct, "target")?.into(),
                        ));
                    }
                } else {
                    mappings.push((text(alias, "alias")?.into(), text(entry, "data")?.into()));
                }
                groups.push((total, mappings));
            }
            if total == 0 {
                return Err(Error::Field("targets"));
            }
            choices.push(Choice { total, groups });
        }
        Ok(Self(choices))
    }

    pub(super) fn resolve(&self, seed: i64, [x, y, z]: Pos) -> Result<BTreeMap<&str, &str>, Error> {
        let mut result = BTreeMap::new();
        let mut random = LegacyRandom::new(seed).fork_positional().at(x, y, z);
        for choice in &self.0 {
            let pick = random.next_int_bound(choice.total)?;
            let (_, group) = choice
                .groups
                .iter()
                .find(|(end, _)| pick < *end)
                .ok_or(Error::Field("targets"))?;
            for (from, to) in group {
                if result.insert(from.as_str(), to.as_str()).is_some() {
                    return Err(Error::Field("duplicate alias"));
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::Aliases;

    #[test]
    fn aliases_reject_invalid_weights_and_duplicate_mappings() {
        let input = |weight| {
            serde_json::json!({
                "type": "minecraft:random",
                "alias": "group",
                "targets": [{"weight":weight, "data":"destination"}],
            })
        };
        let invalid = serde_json::json!({"pool_aliases":[input(0)]});
        assert!(Aliases::load(&invalid).is_err());
        let duplicate = serde_json::json!({"pool_aliases":[input(1), input(2)]});
        let choices = Aliases::load(&duplicate).unwrap();
        assert!(choices.resolve(0, [0; 3]).is_err());
    }
}
