//! Rule descriptors and independent setup selection within each candidate.
use super::{
    BiomeId, Biomes, Choices, Compound, DataPack, Error, Random, RandomSource, SET, Tag, placement,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Vertical {
    Surface,
    Nether,
    Ocean,
    Mountain,
    Underground,
    Buried,
}

impl Vertical {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Surface => "on_land_surface",
            Self::Nether => "in_nether",
            Self::Ocean => "on_ocean_floor",
            Self::Mountain => "in_mountain",
            Self::Underground => "underground",
            Self::Buried => "partly_buried",
        }
    }
}

#[derive(Debug)]
pub(super) struct Climate {
    pub base: f32,
    pub frozen: bool,
}

#[derive(Debug)]
pub(crate) struct Setup {
    pub(super) placement: Vertical,
    pub can_be_cold: bool,
    pub properties: Compound,
    weight: f32,
}

fn float(row: &Value, field: &'static str) -> Result<f32, Error> {
    let number: f32 =
        serde_json::from_value(row[field].clone()).map_err(|_| Error::Field(field))?;
    if !number.is_finite() {
        return Err(Error::Field(field));
    }
    Ok(number)
}

impl Setup {
    pub(crate) fn load(row: &Value) -> Result<Self, Error> {
        let flag = |k: &'static str| row[k].as_bool().ok_or(Error::Field(k));
        let placement = match row["placement"].as_str() {
            Some("on_land_surface") => Vertical::Surface,
            Some("in_nether") => Vertical::Nether,
            Some("on_ocean_floor") => Vertical::Ocean,
            Some("in_mountain") => Vertical::Mountain,
            Some("underground") => Vertical::Underground,
            Some("partly_buried") => Vertical::Buried,
            _ => return Err(Error::Field("placement")),
        };
        let pocket = match float(row, "air_pocket_probability")? {
            0.0 => false,
            1.0 => true,
            _ => return Err(Error::Field("air_pocket_probability")),
        };
        let weight = float(row, "weight")?;
        if weight <= 0.0 {
            return Err(Error::Field("weight"));
        }
        let mut properties = Compound::from([
            ("air_pocket".into(), Tag::Byte(i8::from(pocket))),
            ("mossiness".into(), Tag::Float(float(row, "mossiness")?)),
        ]);
        for field in ["overgrown", "vines", "replace_with_blackstone"] {
            properties.insert(field.into(), Tag::Byte(i8::from(flag(field)?)));
        }
        Ok(Self {
            placement,
            can_be_cold: flag("can_be_cold")?,
            properties,
            weight,
        })
    }
}

#[derive(Debug)]
pub(super) struct Rule {
    pub name: String,
    pub climate: BTreeMap<BiomeId, Climate>,
    setups: Vec<Setup>,
}

impl Rule {
    pub(super) fn load(data: &DataPack, biomes: &Biomes) -> Result<Choices<Self>, Error> {
        let set = data.worldgen("structure_set", SET)?;
        let entries = set["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?;
        let mut rules = Vec::new();
        for entry in entries {
            let name = entry["structure"]
                .as_str()
                .ok_or(Error::Field("structure"))?;
            let weight = entry["weight"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(Error::Field("weight"))?;
            let rule = data.worldgen("structure", name)?;
            let mut climate = BTreeMap::new();
            let mut setups = Vec::new();
            // Retain the Nether choice and its weight during retries. Its
            // biome set cannot match in the normal Overworld.
            if name != "minecraft:ruined_portal_nether" {
                let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
                for biome in placement::biomes(data, tag)? {
                    let id = biomes.id(&biome).ok_or(Error::Field("biome"))?;
                    let config = data.worldgen("biome", &biome)?;
                    let base = float(&config, "temperature")?;
                    let frozen = match config.get("temperature_modifier") {
                        None => false,
                        Some(v) if v == "frozen" => true,
                        _ => return Err(Error::Field("temperature_modifier")),
                    };
                    climate.insert(id, Climate { base, frozen });
                }
                for setup in rule["setups"].as_array().ok_or(Error::Field("setups"))? {
                    setups.push(Setup::load(setup)?);
                }
                if setups.is_empty() {
                    return Err(Error::Field("setups"));
                }
            }
            rules.push((
                weight,
                Self {
                    name: name.to_owned(),
                    climate,
                    setups,
                },
            ));
        }
        Ok(Choices::new(rules)?)
    }

    pub(super) fn select(&self, random: &mut Random) -> Result<&Setup, Error> {
        if let [only] = self.setups.as_slice() {
            return Ok(only);
        }
        let total: f32 = self.setups.iter().map(|s| s.weight).sum();
        let mut pick = random.next_float();
        for setup in &self.setups {
            pick -= setup.weight / total;
            if pick < 0.0 {
                return Ok(setup);
            }
        }
        Err(Error::Field("setup weight"))
    }
}
