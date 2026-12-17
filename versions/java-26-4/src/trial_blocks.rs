//! Java 26.4 trial chamber placement from ordered [jigsaw starts](crate::jigsaw).
//!
//! One immutable [`TrialBlocks`] can serve all seeds with the same registry.
//! Each call uses the caller's live target chunk and counted decoration stream.

mod rules;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration,
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Ignore, JigsawReplacement, PaletteSource, Prepared, Processor, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use rules::Rules;
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;

#[derive(Debug)]
struct Resource {
    prepared: Prepared,
    connectors: JigsawReplacement,
}

/// Immutable chamber templates, connector replacements and stock processor rules.
#[derive(Debug)]
pub struct TrialBlocks {
    resources: BTreeMap<String, Resource>,
    ignore: Ignore,
    rules: Rules,
}

impl TrialBlocks {
    /// Prepare stock templates and bind all possible replacement states.
    ///
    /// # Errors
    /// Rejects unsupported processors, missing data and invalid palettes.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let rules = Rules::load(data, registry)?;
        let ignore = Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?;
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                let id = path
                    .strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")?;
                id.starts_with("trial_chambers/").then_some(id)
            })
            .collect();
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let mut resources = BTreeMap::new();
        for (id, mut prepared) in ids.into_iter().zip(prepared) {
            let connectors = JigsawReplacement::bind(&mut prepared, registry)?;
            rules.bind(&mut prepared, registry)?;
            resources.insert(
                format!("minecraft:{id}"),
                Resource {
                    prepared,
                    connectors,
                },
            );
        }
        Ok(Self {
            resources,
            ignore,
            rules,
        })
    }

    /// Place one linked trial chamber and collect its ordered block entity effects.
    ///
    /// # Errors
    /// Propagates invalid pieces and unavailable live blocks.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
    ) -> Result<Vec<Effect>, Error> {
        let mut effects = Vec::new();
        self.place_with(world, chunk, start, random, |_, effect| {
            effects.push(effect);
            Ok(())
        })?;
        Ok(effects)
    }

    /// Apply each effect as it occurs. The target needs only its own live
    /// blocks. Continue the same random stream across references for this
    /// structure slot. The saved start does not change.
    ///
    /// # Errors
    /// Stops at invalid data, unavailable blocks or a failed callback.
    /// Earlier draws, writes and effects remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if start.structure() != "minecraft:trial_chambers" {
            return Err(Error::Field("trial chamber start"));
        }
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|n| n * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for child in start.children() {
            let (piece, transform, protected) = self.piece(child)?;
            let bounds = transform.bounds(piece.prepared.size())?;
            if (0..3).any(|i| bounds.min[i] > clip.max[i] || bounds.max[i] < clip.min[i]) {
                continue;
            }
            let mut rules = self.rules.processor(&piece.prepared);
            let mut processors: [&mut dyn Processor<W>; 3] =
                [&mut &self.ignore, &mut &piece.connectors, &mut rules];
            let settings = Settings {
                transform,
                clip: Some(clip),
                palette: PaletteSource::Origin,
                waterlogging: false,
                ignore_entities: false,
                known_shape: true,
            };
            let count = if protected { 3 } else { 2 };
            piece
                .prepared
                .place(world, settings, random, &mut processors[..count], &mut sink)?;
        }
        Ok(())
    }

    fn piece(&self, child: &Compound) -> Result<(&Resource, Transform, bool), Error> {
        let elem = child
            .get("pool_element")
            .and_then(Tag::as_compound)
            .ok_or(Error::Field("pool_element"))?;
        if text(child, "id")? != "minecraft:jigsaw"
            || text(child, "liquid_settings")? != "ignore_waterlogging"
            || text(elem, "element_type")? != "minecraft:single_pool_element"
            || text(elem, "projection")? != "rigid"
        {
            return Err(Error::Field("trial pool settings"));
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
        let transform = Transform {
            origin: [field("PosX")?, field("PosY")?, field("PosZ")?],
            rotation,
            ..Transform::default()
        };
        let id = text(elem, "location")?;
        let resource = self
            .resources
            .get(id)
            .ok_or_else(|| Error::MissingTemplate(id.into()))?;
        Ok((resource, transform, rules::enabled(elem)?))
    }
}

fn text<'a>(tag: &'a Compound, key: &'static str) -> Result<&'a str, Error> {
    tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key))
}
