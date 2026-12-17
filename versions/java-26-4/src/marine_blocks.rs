//! Java 26.4 shipwreck and cold and warm ocean ruin placement.
//!
//! The mutable [`Progress`] captures per-owner height and bounding box
//! changes. Share [`MarineBlocks`] across workers, preserving the calling
//! world's reference and target order.

mod height;
mod processors;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource, states},
    heightmaps,
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Ignore, Info, PaletteSource, Prepared, Processor, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{
    LegacyRandom, RandomSource, WorldgenRandom, Xoroshiro, coordinate_seed,
};
use processors::Decay;
use std::collections::{BTreeMap, BTreeSet};

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Family {
    Ship,
    Beached,
    Cold,
    Warm,
}

impl Family {
    fn parse(id: &str) -> Result<Self, Error> {
        match id {
            "minecraft:shipwreck" => Ok(Self::Ship),
            "minecraft:shipwreck_beached" => Ok(Self::Beached),
            "minecraft:ocean_ruin_cold" => Ok(Self::Cold),
            "minecraft:ocean_ruin_warm" => Ok(Self::Warm),
            _ => Err(Error::Field("marine structure")),
        }
    }

    fn biome(self) -> Option<&'static str> {
        match self {
            Self::Cold => Some("COLD"),
            Self::Warm => Some("WARM"),
            Self::Ship | Self::Beached => None,
        }
    }
}

/// Captures the adjusted piece bounds by owner, structure family and child.
#[derive(Debug, Default, Clone)]
pub struct Progress {
    moved: BTreeMap<([i32; 2], Family, usize), Bounds>,
}

impl Progress {
    /// Build an updated start compound. Untouched children retain all original fields.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut tag = start.tag();
        if let Ok(family) = Family::parse(start.structure())
            && let Some(Tag::List(_, children)) = tag.get_mut("Children")
        {
            for (index, child) in children.iter_mut().enumerate() {
                if let Some(bounds) = self.moved.get(&(start.chunk(), family, index))
                    && let Tag::Compound(piece) = child
                {
                    piece.insert(
                        "BB".into(),
                        Tag::IntArray([bounds.min, bounds.max].concat()),
                    );
                    piece.insert("TPY".into(), Tag::Int(bounds.min[1]));
                    if family.biome().is_none() {
                        piece.insert("height_adjusted".into(), Tag::Byte(1));
                    }
                }
            }
        }
        tag
    }
}

/// Precomputed templates, marker positions, and material rules for one world.
#[derive(Debug)]
pub struct MarineBlocks {
    pub(crate) difficulty: crate::spawn_traits::Difficulty,
    templates: BTreeMap<String, Resource>,
    ignore: Ignore,
    ice: BTreeSet<StateId>,
    cold: Archaeology,
    warm: Archaeology,
    air: StateId,
    water: StateId,
    chest: [StateId; 2],
}

#[derive(Debug, Clone, Copy)]
struct Archaeology {
    seed: i64,
    source: StateId,
    replacement: StateId,
    table: &'static str,
}

#[derive(Debug)]
struct Resource {
    prepared: Prepared,
    markers: Vec<(Pos, Marker)>,
}

#[derive(Debug, Clone, Copy)]
enum Marker {
    Ship(&'static str),
    Chest,
    Drowned,
}

struct Segment<'a> {
    resource: &'a Resource,
    transform: Transform,
    family: Family,
    large: bool,
    integrity: f32,
    adjusted: bool,
}

impl MarineBlocks {
    /// Bind all stock hulls and ocean ruins to one registry and seed.
    ///
    /// # Errors
    /// Rejects missing resources, invalid palettes, markers or block tags.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                path.strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")
            })
            .filter(|id| id.starts_with("shipwreck/") || id.starts_with("underwater_ruin/"))
            .collect();
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let ignore = Ignore::new(
            registry,
            "minecraft:block_ignore",
            &["structure_block", "air"],
        )?;
        let state = |name| registry.default_state(name).ok_or(Error::Field(name));
        let cold = Archaeology {
            seed,
            source: state("gravel")?,
            replacement: state("suspicious_gravel")?,
            table: "minecraft:archaeology/ocean_ruin_cold",
        };
        let warm = Archaeology {
            seed,
            source: state("sand")?,
            replacement: state("suspicious_sand")?,
            table: "minecraft:archaeology/ocean_ruin_warm",
        };
        let mut templates = BTreeMap::new();
        for (id, mut template) in ids.into_iter().zip(prepared) {
            if id.starts_with("underwater_ruin/") {
                let rule = if id.contains("warm") { warm } else { cold };
                template.bind(registry, rule.replacement)?;
            }
            templates.insert(format!("minecraft:{id}"), Resource::new(template)?);
        }
        let ice = heightmaps::tag(data, registry, "ice")
            .map_err(decoration::Error::from)?
            .into_iter()
            .map(|name| registry.default_state(&name).ok_or(Error::Field("ice")))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            difficulty: crate::spawn_traits::Difficulty::default(),
            templates,
            ignore,
            ice,
            cold,
            warm,
            air: state("air")?,
            water: state("water")?,
            chest: [
                state("chest")?,
                registry.state_id(
                    "chest",
                    [
                        ("type", "single"),
                        ("waterlogged", "true"),
                        ("facing", "north"),
                    ],
                )?,
            ],
        })
    }

    /// Place one linked start and collect ordered effects.
    ///
    /// # Errors
    /// Propagates invalid data and unavailable live world operations.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
    ) -> Result<Vec<Effect>, Error> {
        let mut effects = Vec::new();
        self.place_with(world, chunk, start, progress, random, |_, effect| {
            effects.push(effect);
            Ok(())
        })?;
        Ok(effects)
    }

    /// Place a linked start with immediate effects. Keep the same counted
    /// random stream for all references in the structure decoration slot.
    /// Supply a centered 3×3 neighborhood for terrain and shape reads.
    ///
    /// # Errors
    /// Stops on an invalid start, height, read, write or callback.
    /// Earlier draws, writes and owner progress remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let family = Family::parse(start.structure())?;
        if chunk
            .into_iter()
            .any(|c| !(-1_875_000..1_875_000).contains(&c))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for (index, tag) in start.children().iter().enumerate() {
            let mut segment = self.segment(tag, family)?;
            let size = segment.resource.prepared.size();
            let key = (start.chunk(), family, index);
            let previous = progress.moved.get(&key).copied();
            let bounds = previous.unwrap_or(segment.transform.bounds(size)?);
            if (0..3).any(|i| bounds.min[i] > clip.max[i] || bounds.max[i] < clip.min[i]) {
                continue;
            }
            segment.transform.origin[1] = match family {
                Family::Cold | Family::Warm => segment.ruin_height(world, &self.ice)?,
                _ if previous.is_some() || segment.adjusted => bounds.min[1],
                _ => segment.ship_height(world, random)?,
            };
            progress.moved.insert(key, segment.transform.bounds(size)?);
            let settings = Settings {
                transform: segment.transform,
                clip: Some(clip),
                palette: PaletteSource::Origin,
                waterlogging: true,
                ignore_entities: false,
                known_shape: false,
            };
            let template = &segment.resource.prepared;
            let mut ignore = &self.ignore;
            let placed = if family.biome().is_some() {
                let rule = if family == Family::Warm {
                    self.warm
                } else {
                    self.cold
                };
                let mut decay = Decay::new(rule, segment.integrity);
                template.place(
                    world,
                    settings,
                    random,
                    &mut [&mut decay, &mut ignore],
                    &mut sink,
                )?
            } else {
                template.place(world, settings, random, &mut [&mut ignore], &mut sink)?
            };
            if placed {
                self.markers(world, &segment, clip, random, &mut sink)?;
            }
        }
        Ok(())
    }

    fn segment<'a>(&'a self, tag: &Compound, family: Family) -> Result<Segment<'a>, Error> {
        let field = |key| tag.get(key).and_then(Tag::as_int).ok_or(Error::Field(key));
        let text = |key| tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key));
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
        let flag = |key| match tag.get(key).and_then(Tag::as_byte) {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => Err(Error::Field(key)),
        };
        let (pivot, large, integrity, adjusted) = if let Some(biome) = family.biome() {
            if text("BiomeType")? != biome
                || text("id")? != "minecraft:orp"
                || id.contains("warm") != (family == Family::Warm)
            {
                return Err(Error::Field("ocean ruin"));
            }
            let Some(&Tag::Float(value)) = tag.get("Integrity") else {
                return Err(Error::Field("Integrity"));
            };
            if !(0.0..=1.0).contains(&value) {
                return Err(Error::Field("Integrity"));
            }
            ([0; 3], flag("IsLarge")?, value, false)
        } else {
            if text("id")? != "minecraft:shipwreck"
                || flag("isBeached")? != (family == Family::Beached)
            {
                return Err(Error::Field("shipwreck"));
            }
            ([4, 0, 15], false, 1.0, flag("height_adjusted")?)
        };
        Ok(Segment {
            resource,
            family,
            large,
            integrity,
            adjusted,
            transform: Transform {
                origin: [field("TPX")?, field("TPY")?, field("TPZ")?],
                pivot,
                rotation,
                ..Transform::default()
            },
        })
    }

    fn markers<W: OreWorld>(
        &self,
        world: &mut W,
        segment: &Segment<'_>,
        clip: Bounds,
        random: &mut Random,
        sink: &mut impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for &(local, marker) in &segment.resource.markers {
            let at = segment.transform.block(local)?;
            if (0..3).any(|i| at[i] < clip.min[i] || at[i] > clip.max[i]) {
                continue;
            }
            let template = &segment.resource.prepared;
            match marker {
                Marker::Ship(table) => {
                    let chest = [at[0], at[1] - 1, at[2]];
                    let state = world
                        .block(chest)
                        .ok_or(decoration::Error::MissingBlock(chest))?;
                    if template.state_info(state)?.default == self.chest[0] {
                        sink(
                            world,
                            Effect::Loot {
                                at: chest,
                                table,
                                loot_seed: random.next_long(),
                            },
                        )?;
                    }
                }
                Marker::Chest => {
                    let state = world.block(at).ok_or(decoration::Error::MissingBlock(at))?;
                    let wet = template.state_info(state)?.has(states::WATER);
                    world.set_block(at, self.chest[usize::from(wet)])?;
                    let table = if segment.large {
                        "minecraft:chests/underwater_ruin_big"
                    } else {
                        "minecraft:chests/underwater_ruin_small"
                    };
                    sink(
                        world,
                        Effect::Loot {
                            at,
                            table,
                            loot_seed: random.next_long(),
                        },
                    )?;
                }
                Marker::Drowned if !self.difficulty.allows("minecraft:drowned") => (),
                Marker::Drowned => {
                    sink(world, Effect::Drowned(at))?;
                    world.set_block(at, if at[1] > 63 { self.air } else { self.water })?;
                }
            }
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
                Some("map_chest") => Marker::Ship("minecraft:chests/shipwreck_map"),
                Some("treasure_chest") => Marker::Ship("minecraft:chests/shipwreck_treasure"),
                Some("supply_chest") => Marker::Ship("minecraft:chests/shipwreck_supply"),
                Some("chest") => Marker::Chest,
                Some("drowned") => Marker::Drowned,
                _ => return Err(Error::Field("marine marker")),
            };
            markers.push((block.at, marker));
        }
        Ok(Self { prepared, markers })
    }
}
