//! Java 26.4 village and abandoned camp placement on a live neighborhood.
//!
//! Dispatch each linked start in order at its decoration slot. Feature
//! elements run immediately using the same random stream as the templates.

pub(crate) mod rules;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource},
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{
        Ignore, Prepared, Settings,
        pool::{self, Resource, text},
    },
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::Compound;
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use rules::{Apply, Rules};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Immutable shared templates, connector assignments and village processor lists.
#[derive(Debug)]
pub struct SettlementBlocks {
    templates: BTreeMap<String, Resource>,
    rules: Rules,
    ignore: Ignore,
}

impl SettlementBlocks {
    /// Prepare all stock village and abandoned camp legacy pool templates.
    ///
    /// # Errors
    /// Rejects malformed stock data, unsupported processors and invalid state bindings.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let rules = Rules::load(data, registry)?;
        let ignore = Ignore::new(
            registry,
            "minecraft:block_ignore",
            &["structure_block", "air"],
        )?;
        let mut templates = pool::resources(data, registry, &["village/", "abandoned_camp/"])?;
        rules.bind(data, &mut templates, registry)?;
        Ok(Self {
            templates,
            rules,
            ignore,
        })
    }

    /// Place a linked start in one target. Supply live blocks including water
    /// neighbors, frozen first-free world surface heights, an immediate effect
    /// sink, and a dispatcher for namespaced **placed** features.
    ///
    /// The feature callback receives its world origin and the ongoing
    /// decoration stream. The owner start stays unchanged.
    ///
    /// # Errors
    /// Returns errors for invalid data, missing terrain and effect or feature
    /// failures. Earlier writes and draws remain visible.
    pub fn place_with<W: OreWorld, E: From<Error>>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
        feature: impl FnMut(&mut W, &str, Pos, &mut Random) -> Result<(), E>,
    ) -> Result<(), E> {
        if !start.structure().starts_with("minecraft:village_")
            && !start.structure().starts_with("minecraft:abandoned_camp_")
        {
            return Err(Error::Field("settlement start").into());
        }
        pool::visit(
            world,
            chunk,
            start,
            random,
            |world, elem, settings, random| {
                let gravity = match text(elem, "projection")? {
                    "terrain_matching" => true,
                    "rigid" => false,
                    _ => return Err(Error::Field("projection")),
                };
                if text(elem, "element_type")? != "minecraft:legacy_single_pool_element" {
                    return Err(Error::Field("settlement pool element"));
                }
                let id = text(elem, "location")?;
                let piece = self
                    .templates
                    .get(id)
                    .ok_or_else(|| Error::MissingTemplate(id.into()))?;
                let mut apply = Apply::new(&self.rules, &piece.template, elem, gravity)?;
                piece.template.place_inner(
                    world,
                    settings,
                    random,
                    &mut [&mut &piece.connectors, &mut apply, &mut &self.ignore],
                    &mut sink,
                    true,
                )
            },
            feature,
        )
    }
}
