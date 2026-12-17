//! Java 26.4 End city block placement and data markers.
//!
//! Interior pieces place air where specified. Connecting pieces preserve
//! existing blocks at air locations. Both ignore structure blocks, then
//! process data markers in template order after ordinary placement.

#[cfg(test)]
mod tests;

pub use crate::template_blocks::Error;
use crate::{
    decoration, end_city,
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Effect as TemplateEffect, Ignore, PaletteSource, Prepared, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Outward normal of the item frame on an End ship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    /// Facing negative Z.
    North,
    /// Facing positive X.
    East,
    /// Facing positive Z.
    South,
    /// Facing negative X.
    West,
}

impl Facing {
    fn ship(rotation: Rotation) -> Self {
        match rotation {
            Rotation::None => Self::South,
            Rotation::Clockwise90 => Self::West,
            Rotation::Clockwise180 => Self::North,
            Rotation::Counterclockwise90 => Self::East,
        }
    }
}

/// Immediate callbacks in stock placement order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    /// Shared template operations, including container loads and loot seeds.
    Template(TemplateEffect),
    /// Unfinalized sentry at the horizontal block center.
    Shulker(Pos),
    /// Item frame containing one elytra.
    Elytra {
        /// Attachment block position in world space.
        at: Pos,
        /// Outward normal after the ship rotation.
        facing: Facing,
    },
}

/// Immutable templates and processor masks shared by workers.
#[derive(Debug)]
pub struct CityBlocks {
    templates: BTreeMap<String, Resource>,
    ignore: [Ignore; 2],
    chest: StateId,
}

#[derive(Debug)]
struct Resource {
    prepared: Prepared,
    markers: Vec<(Pos, Marker)>,
}

#[derive(Debug, Clone, Copy)]
enum Marker {
    Chest,
    Sentry,
    Elytra,
}

struct Segment<'a> {
    resource: &'a Resource,
    transform: Transform,
    ignore: &'a Ignore,
}

impl CityBlocks {
    /// Bind the city's palettes and stock markers to one block registry.
    ///
    /// # Errors
    /// Rejects missing templates, invalid palettes or unsupported markers.
    pub fn new(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                path.strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")
            })
            .filter(|id| id.starts_with("end_city/"))
            .collect();
        if ids.is_empty() {
            return Err(Error::Field("end_city"));
        }
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let mut templates = BTreeMap::new();
        for (id, template) in ids.into_iter().zip(prepared) {
            templates.insert(
                id.trim_start_matches("end_city/").into(),
                Resource::new(template)?,
            );
        }
        Ok(Self {
            templates,
            ignore: [
                Ignore::new(
                    registry,
                    "minecraft:block_ignore",
                    &["structure_block", "air"],
                )?,
                Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?,
            ],
            chest: registry
                .default_state("chest")
                .ok_or(Error::Field("chest"))?,
        })
    }

    /// Place one linked start in a target End chunk. Reuse the same counted
    /// decoration stream across all starts in the End city structure slot.
    /// Shape reads around the target require a live neighbor halo.
    ///
    /// # Errors
    /// Rejects invalid starts, bad coordinates and failed callbacks.
    /// Any earlier draws and writes remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if start.structure() != end_city::ID {
            return Err(Error::Field("end_city"));
        }
        if chunk
            .into_iter()
            .any(|c| !(-1_875_000..1_875_000).contains(&c))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, 1, z],
            max: [x + 15, 255, z + 15],
        };
        for child in start.children() {
            let mut piece = self.segment(child)?;
            let template = &piece.resource.prepared;
            let bounds = piece.transform.bounds(template.size())?;
            if (0..3).any(|i| bounds.min[i] > clip.max[i] || bounds.max[i] < clip.min[i]) {
                continue;
            }
            let settings = Settings {
                transform: piece.transform,
                clip: Some(clip),
                palette: PaletteSource::Origin,
                waterlogging: true,
                ignore_entities: true,
                known_shape: false,
            };
            let placed = template.place(
                world,
                settings,
                random,
                &mut [&mut piece.ignore],
                |world, effect| sink(world, Effect::Template(effect)),
            )?;
            if placed {
                self.markers(world, &piece, clip, random, &mut sink)?;
            }
        }
        Ok(())
    }

    fn segment(&self, tag: &Compound) -> Result<Segment<'_>, Error> {
        let field = |key| tag.get(key).and_then(Tag::as_int).ok_or(Error::Field(key));
        let text = |key| tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key));
        if text("id")? != "minecraft:ecp" {
            return Err(Error::Field("end city piece"));
        }
        let rotation = match text("Rot")? {
            "NONE" => Rotation::None,
            "CLOCKWISE_90" => Rotation::Clockwise90,
            "CLOCKWISE_180" => Rotation::Clockwise180,
            "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
            _ => return Err(Error::Field("Rot")),
        };
        let id = text("Template")?;
        let resource = self
            .templates
            .get(id)
            .ok_or_else(|| Error::MissingTemplate(id.into()))?;
        let overwrite = match tag.get("OW").and_then(Tag::as_byte) {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(Error::Field("OW")),
        };
        Ok(Segment {
            resource,
            transform: Transform {
                origin: [field("TPX")?, field("TPY")?, field("TPZ")?],
                rotation,
                ..Transform::default()
            },
            ignore: &self.ignore[usize::from(overwrite)],
        })
    }

    fn markers<W: OreWorld>(
        &self,
        world: &mut W,
        piece: &Segment<'_>,
        clip: Bounds,
        random: &mut Random,
        sink: &mut impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for &(local, marker) in &piece.resource.markers {
            let at = piece.transform.block(local)?;
            if (0..3).any(|axis| at[axis] < clip.min[axis] || at[axis] > clip.max[axis]) {
                continue;
            }
            let effect = match marker {
                Marker::Sentry => Effect::Shulker(at),
                Marker::Elytra => Effect::Elytra {
                    at,
                    facing: Facing::ship(piece.transform.rotation),
                },
                Marker::Chest => {
                    if at[1] == clip.min[1] {
                        continue;
                    }
                    let chest = [at[0], at[1] - 1, at[2]];
                    let state = world
                        .block(chest)
                        .ok_or(decoration::Error::MissingBlock(chest))?;
                    if piece.resource.prepared.state_info(state)?.default != self.chest {
                        continue;
                    }
                    Effect::Template(TemplateEffect::Loot {
                        at: chest,
                        table: "minecraft:chests/end_city_treasure",
                        loot_seed: random.next_long(),
                    })
                }
            };
            sink(world, effect)?;
        }
        Ok(())
    }
}

impl Resource {
    fn new(prepared: Prepared) -> Result<Self, Error> {
        let mut markers = Vec::new();
        for block in prepared.ordered(0)? {
            let Some(nbt) = block.nbt else {
                continue;
            };
            if nbt.get("mode").and_then(Tag::as_str) != Some("DATA") {
                continue;
            }
            let marker = match nbt.get("metadata").and_then(Tag::as_str) {
                Some("Chest") => Marker::Chest,
                Some("Sentry") => Marker::Sentry,
                Some("Elytra") => Marker::Elytra,
                _ => return Err(Error::Field("end city marker")),
            };
            markers.push((block.at, marker));
        }
        Ok(Self { prepared, markers })
    }
}
