//! Inline template terminals of the desert well overlay.

#[cfg(test)]
mod tests;

use super::{
    BTreeMap, BlockRegistry, DataPack, Effect, Error, OreWorld, Pos, Random, RandomSource,
    ScatteredBlocks, StateId, Tag,
};
use crate::{
    template_blocks::{Info, PaletteSource, Prepared, Processor, Settings},
    templates::{self, Rotation, Transform},
};
use crabgen_worldgen::random::{LegacyRandom, coordinate_seed};
use serde_json::Value;

const ID: &str = "minecraft:desert_well";
const LOOT: &str = "minecraft:archaeology/desert_well";

#[derive(Debug)]
pub(super) struct Well {
    indices: BTreeMap<String, usize>,
    templates: Vec<Prepared>,
}

impl Well {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let feature = data
            .worldgen("feature", ID)
            .map_err(templates::Error::from)?;
        let children = feature["features"]
            .as_array()
            .filter(|list| list.len() == 3)
            .ok_or(Error::Field("well features"))?;
        if feature["type"] != "minecraft:overlay" {
            return Err(Error::Field("well overlay"));
        }
        let ids = [
            "minecraft:desert_well/well",
            "minecraft:desert_well/suspicious_sand",
        ];
        let mut indices = BTreeMap::new();
        for (i, child) in children.iter().enumerate() {
            let leaf = &child["feature"];
            let index = usize::from(i != 0);
            let items = leaf["templates"]
                .as_array()
                .ok_or(Error::Field("well templates"))?;
            let [item] = items.as_slice() else {
                return Err(Error::Field("well template"));
            };
            if leaf["type"] != "minecraft:template"
                || item["weight"] != 1
                || item["data"]["id"] != ids[index]
                || item["data"].get("rotations").is_some()
            {
                return Err(Error::Field("well template"));
            }
            match (index, leaf.get("processors")) {
                (0, None) => (),
                (1, Some(processors)) if loot_rule(processors) => (),
                _ => return Err(Error::Field("well processor")),
            }
            indices.insert(format!("{ID}#/features/{i}/feature"), index);
        }
        Ok(Self {
            indices,
            templates: Prepared::load_many(data, blocks, &ids)?,
        })
    }
}

fn loot_rule(definition: &Value) -> bool {
    let Some([processor]) = definition["processors"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Some([rule]) = processor["rules"].as_array().map(Vec::as_slice) else {
        return false;
    };
    processor["processor_type"] == "minecraft:rule"
        && rule["input_predicate"]["predicate_type"] == "minecraft:block_match"
        && rule["input_predicate"]["block"] == "minecraft:suspicious_sand"
        && rule["location_predicate"]["predicate_type"] == "minecraft:always_true"
        && rule["output_state"] == "minecraft:suspicious_sand"
        && rule["block_entity_modifier"]["type"] == "minecraft:append_loot"
        && rule["block_entity_modifier"]["loot_table"] == LOOT
}

struct Brushable(StateId);

impl<W: OreWorld> Processor<W> for Brushable {
    fn process(
        &mut self,
        _: &W,
        _: &Settings,
        _: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        if self.0 != current.state {
            return Err(Error::Field("well brushable block"));
        }
        let [x, y, z] = current.at;
        let seed = LegacyRandom::new(coordinate_seed(x, y, z)).next_long();
        let data = current.nbt.get_or_insert_default();
        data.insert("LootTable".into(), Tag::String(LOOT.into()));
        data.insert("LootTableSeed".into(), Tag::Long(seed));
        Ok(true)
    }
}

impl ScatteredBlocks {
    /// Whether this is one of the overlay's three inline template IDs.
    #[must_use]
    pub fn supports_well(&self, id: &str) -> bool {
        self.well.indices.contains_key(id)
    }

    /// Place one terminal from the desert well overlay after its nested
    /// placement modifiers. Pass the overlay's existing counted stream.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown terminal, invalid coordinates,
    /// missing reads, invalid payloads or failed writes and effects.
    pub fn desert_well_with<W: OreWorld>(
        &self,
        world: &mut W,
        id: &str,
        at: Pos,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let index = *self
            .well
            .indices
            .get(id)
            .ok_or(Error::Field("well terminal"))?;
        let template = self
            .well
            .templates
            .get(index)
            .ok_or(Error::Field("well template"))?;
        // A singleton weighted list and single palette both consume draws.
        random.next_int_bound(1)?;
        let rotation = match random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        };
        let [width, _, depth] = template.size();
        let mut transform = Transform {
            origin: at,
            rotation,
            ..Transform::default()
        };
        transform.origin = transform.block([-(width / 2), 0, -(depth / 2)])?;
        let settings = Settings {
            transform,
            clip: None,
            palette: PaletteSource::Decoration,
            waterlogging: true,
            ignore_entities: false,
            known_shape: false,
        };
        let mut brushable = Brushable(self.desert.suspicious);
        let mut processors: [&mut dyn Processor<W>; 1] = [&mut brushable];
        let filters = if index == 0 {
            &mut [][..]
        } else {
            &mut processors[..]
        };
        template.place(world, settings, random, filters, |world, request| {
            sink(world, Effect::Template(request))
        })
    }
}
