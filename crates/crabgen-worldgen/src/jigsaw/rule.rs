//! Validated, bounded jigsaw settings from the active release.

use super::{DataPack, Error, Random, RandomSource, aliases::Aliases, number, text};
use crate::beardifier::Adjustment;

/// One stock structure descriptor, before biome resolution and set selection.
#[derive(Debug)]
pub struct Rule {
    pub(super) fingerprint: String,
    pub(super) name: String,
    biomes: String,
    pub(super) start_pool: String,
    pub(super) anchor: Option<String>,
    pub(super) expansion: bool,
    pub(super) surface: bool,
    pub(super) padding: i32,
    pub(super) limit: i32,
    pub(super) depth: i32,
    pub(super) dry: bool,
    adjustment: Adjustment,
    pub(super) aliases: Aliases,
    min: i32,
    max: i32,
}

impl Rule {
    /// Load a stock structure descriptor such as `minecraft:trial_chambers`.
    ///
    /// # Errors
    /// Rejects missing resources, unsupported fields or invalid layout limits.
    pub fn load(data: &DataPack, name: &str) -> Result<Self, Error> {
        let root = data.worldgen("structure", name)?;
        let rule = Self::parse(data, name, &root)?;
        if name == "minecraft:bastion_remnant" {
            rule.validate_bastion()?;
        }
        Ok(rule)
    }

    /// Structure ID supplied during loading.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Raw biome selector, resolved by the provider in the matching registry.
    #[must_use]
    pub fn biomes(&self) -> &str {
        &self.biomes
    }

    /// Verified structure adaptation used to select terrain influences.
    #[must_use]
    pub fn adjustment(&self) -> Adjustment {
        self.adjustment
    }

    pub(super) fn inflation(&self) -> i32 {
        if self.adjustment == Adjustment::None {
            0
        } else {
            12
        }
    }

    fn validate_bastion(&self) -> Result<(), Error> {
        if self.min != 33
            || self.max != 33
            || self.start_pool != "minecraft:bastion/starts"
            || self.depth != 6
            || self.limit != 80
            || self.padding != 0
            || self.anchor.is_some()
            || self.surface
            || self.dry
            || self.expansion
            || self.inflation() != 0
        {
            return Err(Error::Field("bastion_remnant"));
        }
        Ok(())
    }

    fn parse(data: &DataPack, name: &str, rule: &serde_json::Value) -> Result<Self, Error> {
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
            adjustment: match rule
                .get("terrain_adaptation")
                .and_then(serde_json::Value::as_str)
            {
                None | Some("none") => Adjustment::None,
                Some("beard_box") => Adjustment::BeardBox,
                Some("beard_thin") => Adjustment::BeardThin,
                Some("bury") => Adjustment::Bury,
                Some("encapsulate") => Adjustment::Encapsulate,
                _ => return Err(Error::Field("terrain_adaptation")),
            },
            aliases: Aliases::load(rule)?,
            biomes: text(rule, "biomes")?.to_owned(),
            fingerprint: data.fingerprint().to_owned(),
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
