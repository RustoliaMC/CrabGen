//! Java 26.4 ruined portal template processing and surrounding block placement.
//!
//! The chunk containing the transformed template center places the whole
//! portal. Keep writable neighbors in a 3×3 window about that chunk.

mod materials;
mod spread;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource, states},
    feature_values, heightmaps,
    ores::OreWorld,
    pieces::Generated,
    template_blocks::{Ignore, Info, PaletteSource, Prepared, Processor, Settings},
    templates::{Bounds, Mirror, Rotation, Transform},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{
    LegacyRandom, RandomSource, WorldgenRandom, Xoroshiro, coordinate_seed,
};
use materials::{Materials, Weather};
use spread::Spread;
use std::collections::{BTreeMap, BTreeSet};

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

/// Prepared portal templates and state bindings shared across seeds.
#[derive(Debug)]
pub struct RuinedPortalBlocks {
    resources: BTreeMap<String, Resource>,
    materials: Materials,
    ignore: [Ignore; 2],
}

#[derive(Debug)]
struct Resource {
    template: Prepared,
    marker: Option<(Pos, StateId)>,
}

#[derive(Debug, Clone, Copy)]
enum Level {
    Land,
    Ocean,
    Buried,
    Nether,
}

#[derive(Debug, Clone, Copy)]
struct Portal<'a> {
    resource: &'a Resource,
    transform: Transform,
    bounds: Bounds,
    center: Pos,
    level: Level,
    cold: bool,
    air_pocket: bool,
    growth: Growth,
    mossiness: f32,
}

#[derive(Debug, Clone, Copy)]
enum Growth {
    None,
    Vines,
    Jungle,
}

impl RuinedPortalBlocks {
    /// Prepare all 13 stock templates, marker states, replacement rules
    /// and support predicates.
    ///
    /// # Errors
    /// Propagates unavailable templates and invalid state data.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        Self::load(data, registry, false)
    }

    pub(crate) fn load(
        data: &DataPack,
        registry: &BlockRegistry,
        nether: bool,
    ) -> Result<Self, Error> {
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                let id = path
                    .strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")?;
                id.starts_with("ruined_portal/").then_some(id)
            })
            .collect();
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let materials = Materials::new(data, registry, &prepared, nether)?;
        let mut resources = BTreeMap::new();
        for (id, mut template) in ids.into_iter().zip(prepared) {
            materials.bind(registry, &mut template)?;
            let mut marker = None;
            for block in template.ordered(0)? {
                if template.state_info(block.state)?.default != materials.jigsaw {
                    continue;
                }
                let target = match block
                    .nbt
                    .as_ref()
                    .and_then(|n| n.get("final_state"))
                    .and_then(Tag::as_str)
                {
                    Some("minecraft:netherrack") => materials.rock,
                    Some("minecraft:air") => materials.air,
                    _ => return Err(Error::Field("portal marker")),
                };
                if marker.replace((block.at, target)).is_some() {
                    return Err(Error::Field("multiple portal markers"));
                }
            }
            resources.insert(format!("minecraft:{id}"), Resource { template, marker });
        }
        let ignore = |ids: &[&str]| Ignore::new(registry, "minecraft:block_ignore", ids);
        Ok(Self {
            resources,
            materials,
            ignore: [
                ignore(&["structure_block", "air"])?,
                ignore(&["structure_block"])?,
            ],
        })
    }

    /// Place one linked start and collect ordered effects.
    ///
    /// # Errors
    /// Returns errors for malformed starts or unavailable world operations.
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

    /// Process a linked start using its structure slot stream. Deliver the
    /// chest payload and all scheduling effects immediately. Temporary jigsaws
    /// are resolved inside the call and leave no block entity.
    ///
    /// # Errors
    /// Stops on invalid input, missing heights or failed live operations.
    /// Earlier draws and writes remain visible.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.run(world, chunk, start, random, sink, |_, _| {})
    }

    fn run<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
        trace: impl FnMut(u8, i32),
    ) -> Result<(), Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let portal = self.portal(start)?;
        let [x, y, z] = portal.center;
        if [x >> 4, z >> 4] != chunk || !(-63..=319).contains(&y) {
            return Ok(());
        }
        let marker = portal.marker()?;
        let settings = Settings {
            transform: portal.transform,
            clip: Some(portal.bounds),
            palette: PaletteSource::Origin,
            waterlogging: true,
            ignore_entities: false,
            known_shape: false,
        };
        let template = &portal.resource.template;
        let mut weather = Weather::new(portal, &self.materials);
        template.place(
            world,
            settings,
            random,
            &mut [
                &mut &self.ignore[usize::from(portal.air_pocket)],
                &mut weather,
            ],
            |world, effect| {
                // A submerged chest may be replaced by lava before the
                // template tries to retrieve its now absent block entity.
                let temporary = match &effect {
                    Effect::BlockEntity { at, state, nbt } => {
                        let block = template.state_info(*state)?.default;
                        if block == self.materials.jigsaw
                            && (marker.map(|m| m.0) != Some(*at)
                                || text(nbt, "id")? != "minecraft:jigsaw")
                        {
                            return Err(Error::Field("portal jigsaw"));
                        }
                        block == self.materials.lava || block == self.materials.jigsaw
                    }
                    Effect::Changed(at) => {
                        let state = world
                            .block(*at)
                            .ok_or(decoration::Error::MissingBlock(*at))?;
                        let block = template.state_info(state)?.default;
                        block == self.materials.lava || block == self.materials.jigsaw
                    }
                    _ => false,
                };
                if temporary {
                    Ok(())
                } else {
                    sink(world, effect)
                }
            },
        )?;
        if let Some((at, state)) = marker {
            world.set_block(at, state)?;
        }
        Spread::apply(world, random, portal, &self.materials, trace)
    }

    fn portal(&self, start: &Generated) -> Result<Portal<'_>, Error> {
        let [child] = start.children() else {
            return Err(Error::Field("portal children"));
        };
        if text(child, "id")? != "minecraft:rupo" {
            return Err(Error::Field("portal piece"));
        }
        let id = text(child, "Template")?;
        let resource = self
            .resources
            .get(id)
            .ok_or_else(|| Error::MissingTemplate(id.into()))?;
        let [width, _, length] = resource.template.size();
        let field = |k| child.get(k).and_then(Tag::as_int).ok_or(Error::Field(k));
        let transform = Transform {
            origin: [field("TPX")?, field("TPY")?, field("TPZ")?],
            pivot: [width / 2, 0, length / 2],
            mirror: match text(child, "Mirror")? {
                "NONE" => Mirror::None,
                "FRONT_BACK" => Mirror::FrontBack,
                _ => return Err(Error::Field("portal mirror")),
            },
            rotation: match text(child, "Rotation")? {
                "NONE" => Rotation::None,
                "CLOCKWISE_90" => Rotation::Clockwise90,
                "CLOCKWISE_180" => Rotation::Clockwise180,
                "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
                _ => return Err(Error::Field("portal rotation")),
            },
        };
        let bounds = transform.bounds(resource.template.size())?;
        if bounds != start.bounds() {
            return Err(Error::Field("portal bounds"));
        }
        let center =
            std::array::from_fn(|i| bounds.min[i] + (bounds.max[i] - bounds.min[i] + 1) / 2);
        let level = match text(child, "VerticalPlacement")? {
            "on_land_surface" => Level::Land,
            "on_ocean_floor" => Level::Ocean,
            "underground" | "partly_buried" | "in_mountain" => Level::Buried,
            "in_nether" => Level::Nether,
            _ => return Err(Error::Field("portal level")),
        };
        let props = child
            .get("Properties")
            .and_then(Tag::as_compound)
            .ok_or(Error::Field("Properties"))?;
        let flag = |k| match props.get(k) {
            Some(Tag::Byte(v @ (0 | 1))) => Ok(*v == 1),
            _ => Err(Error::Field(k)),
        };
        if flag("replace_with_blackstone")? != matches!(level, Level::Nether)
            || self.materials.nether() != matches!(level, Level::Nether)
        {
            return Err(Error::Field("nether portal"));
        }
        let Some(&Tag::Float(mossiness)) = props.get("mossiness") else {
            return Err(Error::Field("mossiness"));
        };
        let growth = match (flag("vines")?, flag("overgrown")?) {
            (true, true) => Growth::Jungle,
            (true, false) => Growth::Vines,
            (false, false) => Growth::None,
            (false, true) => return Err(Error::Field("portal growth")),
        };
        Ok(Portal {
            resource,
            transform,
            bounds,
            center,
            level,
            cold: flag("cold")?,
            air_pocket: flag("air_pocket")?,
            growth,
            mossiness,
        })
    }
}

impl Portal<'_> {
    fn marker(self) -> Result<Option<(Pos, StateId)>, Error> {
        self.resource
            .marker
            .map(|(pos, id)| Ok((self.transform.block(pos)?, id)))
            .transpose()
    }
}

fn text<'a>(tag: &'a Compound, key: &'static str) -> Result<&'a str, Error> {
    tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key))
}
