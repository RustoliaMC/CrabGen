//! Resolve structure choices and the bounded stock jigsaw settings.

use super::{
    Biomes, Choices, DataPack, Error, Random, RandomSource, aliases::Aliases, number, placement,
    text,
};
use crate::biomes::BiomeId;
use std::collections::BTreeSet;

#[derive(Debug)]
pub(super) struct Rule {
    pub name: String,
    pub start_pool: String,
    pub anchor: Option<String>,
    pub expansion: bool,
    pub surface: bool,
    pub padding: i32,
    pub limit: i32,
    pub depth: i32,
    pub dry: bool,
    pub inflation: i32,
    pub aliases: Aliases,
    pub biomes: BTreeSet<BiomeId>,
    min: i32,
    max: i32,
}

impl Rule {
    pub(super) fn load(
        data: &DataPack,
        biomes: &Biomes,
        set: &str,
    ) -> Result<Choices<Self>, Error> {
        let descriptor = data.worldgen("structure_set", set)?;
        let entries = descriptor["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?;
        let mut rules = Vec::new();
        for entry in entries {
            let name = text(entry, "structure")?;
            let weight = number(entry, "weight")?;
            let rule = data.worldgen("structure", name)?;
            let names = placement::biomes(data, text(&rule, "biomes")?)?;
            let allowed = names
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
            rules.push((weight, Self::parse(name, &rule, allowed)?));
        }
        Ok(Choices::new(rules)?)
    }

    pub(super) fn bastion(data: &DataPack) -> Result<Self, Error> {
        let name = "minecraft:bastion_remnant";
        let root = data.worldgen("structure", name)?;
        // The shared set has already validated the rotated start's biome.
        let rule = Self::parse(name, &root, BTreeSet::new())?;
        if rule.min != 33
            || rule.max != 33
            || rule.start_pool != "minecraft:bastion/starts"
            || rule.depth != 6
            || rule.limit != 80
            || rule.padding != 0
            || rule.anchor.is_some()
            || rule.surface
            || rule.dry
            || rule.expansion
            || rule.inflation != 0
        {
            return Err(Error::Field("bastion_remnant"));
        }
        Ok(rule)
    }

    fn parse(
        name: &str,
        rule: &serde_json::Value,
        allowed: BTreeSet<BiomeId>,
    ) -> Result<Self, Error> {
        if text(rule, "type")? != "minecraft:jigsaw" {
            return Err(Error::Field("type"));
        }
        let height = &rule["start_height"];
        let (min, max) = if height["type"] == "minecraft:uniform" {
            (
                number(&height["min_inclusive"], "absolute")?,
                number(&height["max_inclusive"], "absolute")?,
            )
        } else {
            let y = number(height, "absolute")?;
            (y, y)
        };
        let depth = number(rule, "size")?;
        let limit = number(rule, "max_distance_from_center")?;
        let padding = rule
            .get("dimension_padding")
            .map(|_| number(rule, "dimension_padding"))
            .transpose()?
            .unwrap_or(0);
        if !(-64..=319).contains(&min)
            || !(min..=319).contains(&max)
            || !(1..=20).contains(&depth)
            || !(1..=116).contains(&limit)
            || !(0..=192).contains(&padding)
        {
            return Err(Error::Field("jigsaw limits"));
        }
        let surface = match rule.get("project_start_to_heightmap") {
            None => false,
            Some(v) if v == "WORLD_SURFACE_WG" => true,
            _ => return Err(Error::Field("project_start_to_heightmap")),
        };
        let dry = match rule.get("liquid_settings") {
            None => false,
            Some(v) if v == "ignore_waterlogging" => true,
            _ => return Err(Error::Field("liquid_settings")),
        };
        let anchor = rule
            .get("start_jigsaw_name")
            .map(|_| text(rule, "start_jigsaw_name").map(str::to_owned))
            .transpose()?;
        Ok(Self {
            name: name.to_owned(),
            start_pool: text(rule, "start_pool")?.to_owned(),
            anchor,
            expansion: rule["use_expansion_hack"]
                .as_bool()
                .ok_or(Error::Field("use_expansion_hack"))?,
            surface,
            padding,
            limit,
            depth,
            dry,
            inflation: match rule
                .get("terrain_adaptation")
                .and_then(serde_json::Value::as_str)
            {
                None | Some("none") => 0,
                Some("beard_box" | "beard_thin" | "bury" | "encapsulate") => 12,
                _ => return Err(Error::Field("terrain_adaptation")),
            },
            aliases: Aliases::load(rule)?,
            biomes: allowed,
            min,
            max,
        })
    }

    pub(super) fn height(&self, random: &mut Random) -> Result<i32, Error> {
        if self.min == self.max {
            Ok(self.min)
        } else {
            Ok(self.min + random.next_int_bound(self.max - self.min + 1)?)
        }
    }
}
