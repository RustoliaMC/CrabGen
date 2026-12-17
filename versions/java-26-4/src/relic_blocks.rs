//! Normal Overworld outpost, trail ruin and ancient city block placement.
//!
//! Share one immutable table per seed. Clay, stone and loot substitutions are
//! prepared per piece before applying any live writes.

mod processors;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{
        Ignore,
        pool::{self, Resource, text},
    },
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use processors::{Pipeline, Processors};
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;

/// Compiled 26.4 pool elements, terrain rules and world-seeded archaeology.
#[derive(Debug)]
pub struct RelicBlocks {
    templates: BTreeMap<String, Resource>,
    lists: Processors,
    legacy_ignore: Ignore,
    modern_ignore: Ignore,
}

impl RelicBlocks {
    /// Bind the stock templates and processor outputs for this world seed.
    ///
    /// # Errors
    /// Returns an error for missing or unsupported template and processor data.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        let mut templates = pool::resources(
            data,
            registry,
            &["pillager_outpost/", "trail_ruins/", "ancient_city/"],
        )?;
        let lists = Processors::load(data, registry, seed)?;
        for piece in templates.values_mut() {
            lists.bind(&mut piece.template, registry)?;
        }
        Ok(Self {
            templates,
            lists,
            legacy_ignore: Ignore::new(
                registry,
                "minecraft:block_ignore",
                &["structure_block", "air"],
            )?,
            modern_ignore: Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?,
        })
    }

    /// Place one linked start in the target chunk using its decoration stream.
    /// Apply effects immediately. Dispatch the ancient city sculk placed feature
    /// with the same stream. Outposts can request frozen world surface heights.
    /// The start stays unchanged.
    ///
    /// # Errors
    /// Propagates invalid data, missing terrain or failures from either callback.
    /// Earlier mutations and random draws remain visible on failure.
    pub fn place_with<W: OreWorld, E: From<Error>>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
        feature: impl FnMut(&mut W, &str, [i32; 3], &mut Random) -> Result<(), E>,
    ) -> Result<(), E> {
        if !matches!(
            start.structure(),
            "minecraft:pillager_outpost" | "minecraft:trail_ruins" | "minecraft:ancient_city"
        ) {
            return Err(Error::Field("relic start").into());
        }
        pool::visit(
            world,
            chunk,
            start,
            random,
            |world, elem, settings, random| {
                let id = text(elem, "location")?;
                let piece = self
                    .templates
                    .get(id)
                    .ok_or_else(|| Error::MissingTemplate(id.into()))?;
                let mut pipeline = Pipeline::new(&self.lists, &piece.template, elem)?;
                let mut connectors = &piece.connectors;
                match text(elem, "element_type")? {
                    "minecraft:legacy_single_pool_element" => piece.template.place_inner(
                        world,
                        settings,
                        random,
                        &mut [&mut connectors, &mut pipeline, &mut &self.legacy_ignore],
                        &mut sink,
                        true,
                    ),
                    "minecraft:single_pool_element" => piece.template.place_inner(
                        world,
                        settings,
                        random,
                        &mut [&mut &self.modern_ignore, &mut connectors, &mut pipeline],
                        &mut sink,
                        true,
                    ),
                    _ => Err(Error::Field("relic element_type")),
                }
            },
            feature,
        )
    }
}
