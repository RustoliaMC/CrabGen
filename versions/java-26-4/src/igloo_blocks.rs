//! Java Edition 26.4 igloo placement on the frozen generation surface.
//!
//! Keep [`Progress`] per world. The immutable template position stays at
//! the start's nominal height while the saved bounding box moves to terrain.

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource},
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Ignore, Prepared, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::{BTreeMap, BTreeSet};

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];
type Owner = ([i32; 2], usize);

/// Piece bounds visited so far for one world, separate from generated starts.
#[derive(Debug, Default, Clone)]
pub struct Progress {
    moved: BTreeMap<Owner, Bounds>,
}

impl Progress {
    /// Return a fresh start compound with only processed piece bounds updated.
    #[must_use]
    pub fn apply(&self, start: &Generated) -> Compound {
        let mut tag = start.tag();
        if start.structure() == "minecraft:igloo"
            && let Some(Tag::List(_, children)) = tag.get_mut("Children")
        {
            for (i, child) in children.iter_mut().enumerate() {
                if let Some(bounds) = self.moved.get(&(start.chunk(), i))
                    && let Tag::Compound(piece) = child
                {
                    piece.insert(
                        "BB".into(),
                        Tag::IntArray([bounds.min, bounds.max].concat()),
                    );
                }
            }
        }
        tag
    }
}

/// Bound basement, ladder and roof templates with marker rules.
#[derive(Debug)]
pub struct IglooBlocks {
    bottom: Prepared,
    middle: Prepared,
    top: Prepared,
    markers: Ignore,
    chest: BTreeSet<StateId>,
    open: BTreeSet<StateId>,
    air: StateId,
    snow: StateId,
}

struct Segment<'a> {
    template: &'a Prepared,
    transform: Transform,
    sample: Pos,
    top: bool,
}

impl IglooBlocks {
    /// Bind all three stock igloo templates once per registry.
    ///
    /// # Errors
    /// Rejects missing resources or unexpected palettes and markers.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let ids = ["igloo/bottom", "igloo/middle", "igloo/top"];
        let [bottom, middle, top] = Prepared::load_many(data, registry, &ids)?
            .try_into()
            .map_err(|_| Error::Field("templates"))?;
        let markers = Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?;
        let mut chest = BTreeSet::new();
        let mut open = BTreeSet::new();
        for raw in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(raw);
            let name = registry.state(id).ok_or(Error::Field("block"))?.name();
            match name {
                "minecraft:chest" => {
                    chest.insert(id);
                }
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                | "minecraft:ladder" => {
                    open.insert(id);
                }
                _ => {}
            }
        }
        let state = |name| registry.default_state(name).ok_or(Error::Field(name));
        let result = Self {
            bottom,
            middle,
            top,
            markers,
            chest,
            open,
            air: state("air")?,
            snow: state("snow_block")?,
        };
        for template in [&result.bottom, &result.middle, &result.top] {
            if template.template().palettes().len() != 1 {
                return Err(Error::Field("igloo palette"));
            }
        }
        Ok(result)
    }

    /// Place a linked start and collect ordered template effects.
    ///
    /// # Errors
    /// Propagates invalid data and unavailable world reads or writes.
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

    /// Place one linked start at the igloo decoration slot. The world must
    /// allow adjacent reads and writes for shape and hatch updates. Pass the
    /// same mutable stream through every reference in slot order.
    ///
    /// # Errors
    /// Stops at the first invalid piece, missing column or failed effect.
    /// Earlier writes, progress and draws remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        progress: &mut Progress,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if start.structure() != "minecraft:igloo" {
            return Err(Error::Field("structure"));
        }
        if chunk
            .into_iter()
            .any(|c| !(-1_875_000..1_875_000).contains(&c))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|c| c * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        for (index, tag) in start.children().iter().enumerate() {
            let segment = self.segment(tag)?;
            let key = (start.chunk(), index);
            let original = segment.transform.bounds(segment.template.size())?;
            let current = progress.moved.get(&key).unwrap_or(&original);
            if (0..3).any(|i| current.max[i] < clip.min[i] || current.min[i] > clip.max[i]) {
                continue;
            }
            let [col, _, row] = segment.transform.block(segment.sample)?;
            let column = [col, row];
            let source = HeightSource::WorldSurfaceWg;
            let height = world
                .height(source, column)
                .ok_or(decoration::Error::MissingHeight(source, column))?;
            if !(-64..=320).contains(&height) {
                return Err(Error::Field("surface height"));
            }
            let mut transform = segment.transform;
            transform.origin[1] += height - 91;
            progress
                .moved
                .insert(key, transform.bounds(segment.template.size())?);
            let settings = Settings {
                transform,
                clip: Some(clip),
                palette: crate::template_blocks::PaletteSource::Origin,
                waterlogging: false,
                ignore_entities: false,
                known_shape: false,
            };
            if segment.template.place(
                world,
                settings,
                random,
                &mut [&mut &self.markers],
                &mut sink,
            )? {
                self.markers(world, segment.template, transform, clip, random, &mut sink)?;
            }
            if segment.top {
                // This check is deliberately independent of the placement clip.
                let at = transform.block([3, 0, 5])?;
                let below = [at[0], at[1] - 1, at[2]];
                let state = world
                    .block(below)
                    .ok_or(decoration::Error::MissingBlock(below))?;
                if !self.open.contains(&state) {
                    world.set_block(at, self.snow)?;
                }
            }
        }
        Ok(())
    }

    fn segment<'a>(&'a self, tag: &Compound) -> Result<Segment<'a>, Error> {
        if tag.get("id").and_then(Tag::as_str) != Some("minecraft:iglu") {
            return Err(Error::Field("id"));
        }
        let field = |key| tag.get(key).and_then(Tag::as_int).ok_or(Error::Field(key));
        let origin = [field("TPX")?, field("TPY")?, field("TPZ")?];
        let rotation = match tag.get("Rot").and_then(Tag::as_str) {
            Some("NONE") => Rotation::None,
            Some("CLOCKWISE_90") => Rotation::Clockwise90,
            Some("CLOCKWISE_180") => Rotation::Clockwise180,
            Some("COUNTERCLOCKWISE_90") => Rotation::Counterclockwise90,
            _ => return Err(Error::Field("Rot")),
        };
        let (template, pivot, sample, top) = match tag.get("Template").and_then(Tag::as_str) {
            Some("minecraft:igloo/top") => (&self.top, [3, 5, 5], [3, 0, 0], true),
            Some("minecraft:igloo/middle") => (&self.middle, [1, 3, 1], [1, 0, -4], false),
            Some("minecraft:igloo/bottom") => (&self.bottom, [3, 6, 7], [3, 0, 2], false),
            _ => return Err(Error::Field("Template")),
        };
        Ok(Segment {
            template,
            sample,
            top,
            transform: Transform {
                origin,
                pivot,
                rotation,
                ..Transform::default()
            },
        })
    }

    fn markers<W: OreWorld>(
        &self,
        world: &mut W,
        template: &Prepared,
        transform: Transform,
        clip: Bounds,
        random: &mut Random,
        sink: &mut impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for marker in template
            .ordered(0)?
            .filter(|info| self.markers.matches(info.state))
        {
            let at = transform.block(marker.at)?;
            if (0..3).any(|i| at[i] < clip.min[i] || at[i] > clip.max[i]) {
                continue;
            }
            let data = marker.nbt.ok_or(Error::Field("marker nbt"))?;
            if data.get("mode").and_then(Tag::as_str) != Some("DATA")
                || data.get("metadata").and_then(Tag::as_str) != Some("chest")
            {
                return Err(Error::Field("igloo marker"));
            }
            world.set_block(at, self.air)?;
            let chest = [at[0], at[1] - 1, at[2]];
            let state = world
                .block(chest)
                .ok_or(decoration::Error::MissingBlock(chest))?;
            if self.chest.contains(&state) {
                sink(
                    world,
                    Effect::IglooChest {
                        at: chest,
                        loot_seed: random.next_long(),
                    },
                )?;
            }
        }
        Ok(())
    }
}
