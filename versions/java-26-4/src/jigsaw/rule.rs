//! Resolve structure choices and the bounded stock Overworld jigsaw settings.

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
            if text(&rule, "type")? != "minecraft:jigsaw" {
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
            let depth = number(&rule, "size")?;
            let limit = number(&rule, "max_distance_from_center")?;
            let padding = rule
                .get("dimension_padding")
                .map(|_| number(&rule, "dimension_padding"))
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
            let names = placement::biomes(data, text(&rule, "biomes")?)?;
            let allowed = names
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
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
                .map(|_| text(&rule, "start_jigsaw_name").map(str::to_owned))
                .transpose()?;
            rules.push((
                weight,
                Self {
                    name: name.to_owned(),
                    start_pool: text(&rule, "start_pool")?.to_owned(),
                    anchor,
                    expansion: rule["use_expansion_hack"]
                        .as_bool()
                        .ok_or(Error::Field("use_expansion_hack"))?,
                    surface,
                    padding,
                    limit,
                    depth,
                    dry,
                    aliases: Aliases::load(&rule)?,
                    biomes: allowed,
                    min,
                    max,
                },
            ));
        }
        Ok(Choices::new(rules)?)
    }

    pub(super) fn height(&self, random: &mut Random) -> Result<i32, Error> {
        if self.min == self.max {
            Ok(self.min)
        } else {
            Ok(self.min + random.next_int_bound(self.max - self.min + 1)?)
        }
    }
}
