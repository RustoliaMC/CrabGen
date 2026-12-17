//! Java 26.4 village and abandoned camp placement on a live neighborhood.
//!
//! Dispatch each linked start in order at its decoration slot. Feature
//! elements run immediately using the same random stream as the templates.

mod rules;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource},
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Ignore, JigsawReplacement, PaletteSource, Prepared, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use rules::{Apply, Rules};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

#[derive(Debug)]
struct Resource {
    template: Prepared,
    connectors: JigsawReplacement,
}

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
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                let id = path
                    .strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")?;
                (id.starts_with("village/") || id.starts_with("abandoned_camp/")).then_some(id)
            })
            .collect();
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let mut templates = BTreeMap::new();
        for (id, mut template) in ids.into_iter().zip(prepared) {
            let connectors = JigsawReplacement::bind(&mut template, registry)?;
            templates.insert(
                format!("minecraft:{id}"),
                Resource {
                    template,
                    connectors,
                },
            );
        }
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
        mut feature: impl FnMut(&mut W, &str, Pos, &mut Random) -> Result<(), E>,
    ) -> Result<(), E> {
        if !start.structure().starts_with("minecraft:village_")
            && !start.structure().starts_with("minecraft:abandoned_camp_")
        {
            return Err(Error::Field("settlement start").into());
        }
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::from(decoration::Error::Chunk(chunk)).into());
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for child in start.children() {
            if !intersects(child, clip)? {
                continue;
            }
            let elem = child
                .get("pool_element")
                .and_then(Tag::as_compound)
                .ok_or(Error::Field("pool_element"))?;
            let transform = transform(child)?;
            let gravity = match text(elem, "projection")? {
                "terrain_matching" => true,
                "rigid" => false,
                _ => return Err(Error::Field("projection").into()),
            };
            match text(elem, "element_type")? {
                "minecraft:feature_pool_element" if !gravity => {
                    feature(world, text(elem, "feature")?, transform.origin, random)?;
                    continue;
                }
                "minecraft:legacy_single_pool_element" => {}
                _ => return Err(Error::Field("settlement pool element").into()),
            }
            let id = text(elem, "location")?;
            let piece = self
                .templates
                .get(id)
                .ok_or_else(|| Error::MissingTemplate(id.into()))?;
            let mut apply = Apply::new(&self.rules, &piece.template, elem, gravity)?;
            let settings = Settings {
                transform,
                clip: Some(clip),
                palette: PaletteSource::Origin,
                waterlogging: true,
                ignore_entities: false,
                known_shape: true,
            };
            piece.template.place_inner(
                world,
                settings,
                random,
                &mut [&mut &piece.connectors, &mut apply, &mut &self.ignore],
                &mut sink,
                true,
            )?;
        }
        Ok(())
    }
}

fn text<'a>(tag: &'a Compound, key: &'static str) -> Result<&'a str, Error> {
    tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key))
}

fn intersects(child: &Compound, clip: Bounds) -> Result<bool, Error> {
    let Some(Tag::IntArray(bounds)) = child.get("BB") else {
        return Err(Error::Field("BB"));
    };
    if bounds.len() != 6 || (0..3).any(|i| bounds[i] > bounds[i + 3]) {
        return Err(Error::Field("BB"));
    }
    Ok((0..3).all(|i| bounds[i] <= clip.max[i] && bounds[i + 3] >= clip.min[i]))
}

fn transform(child: &Compound) -> Result<Transform, Error> {
    if text(child, "id")? != "minecraft:jigsaw" || child.contains_key("liquid_settings") {
        return Err(Error::Field("settlement pool settings"));
    }
    let rotation = match text(child, "rotation")? {
        "NONE" => Rotation::None,
        "CLOCKWISE_90" => Rotation::Clockwise90,
        "CLOCKWISE_180" => Rotation::Clockwise180,
        "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
        _ => return Err(Error::Field("rotation")),
    };
    let field = |key| {
        child
            .get(key)
            .and_then(Tag::as_int)
            .ok_or(Error::Field(key))
    };
    Ok(Transform {
        origin: [field("PosX")?, field("PosY")?, field("PosZ")?],
        rotation,
        ..Transform::default()
    })
}
