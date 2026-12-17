//! Woodland mansion template placement, residents and foundations.

mod markers;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, states},
    ores::OreWorld,
    pieces::Generated,
    spawn_traits::{Difficulty, SpawnTraits},
    template_blocks::{Ignore, PaletteSource, Prepared, Settings, pool::text},
    templates::{Bounds, Mirror, Rotation, Transform},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use markers::Resource;
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// A persistent resident created by a mansion marker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resident {
    /// A spellcaster before its first spell.
    Evoker(SpawnTraits),
    /// A guard with an iron axe.
    Vindicator(SpawnTraits, crate::spawn_traits::Enchantments),
    /// One member of a newly instantiated group.
    Allay(SpawnTraits),
}

impl Resident {
    /// Draw the guard's common traits followed by the iron axe roll.
    ///
    /// # Errors
    /// Fails on a disallowed difficulty or a rejected equipment draw.
    pub fn vindicator(
        difficulty: Difficulty,
        region: &mut impl RandomSource,
    ) -> Result<Self, Error> {
        if !difficulty.allows("minecraft:vindicator") {
            return Err(Error::Field("peaceful vindicator"));
        }
        let traits = SpawnTraits::draw(region);
        let upgrades = crate::spawn_traits::Enchantments::draw(
            difficulty,
            Some("minecraft:iron_axe"),
            None,
            region,
        )?;
        Ok(Self::Vindicator(traits, upgrades))
    }

    /// Registry key for the resident.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Evoker(_) => "minecraft:evoker",
            Self::Vindicator(..) => "minecraft:vindicator",
            Self::Allay(_) => "minecraft:allay",
        }
    }

    /// Structure-spawn random values used by the save layer.
    #[must_use]
    pub fn traits(self) -> SpawnTraits {
        match self {
            Self::Evoker(traits) | Self::Vindicator(traits, _) | Self::Allay(traits) => traits,
        }
    }
}

/// Compiled mansion templates and stock marker assignments.
#[derive(Debug)]
pub struct MansionBlocks {
    pub(crate) difficulty: Difficulty,
    templates: BTreeMap<String, Resource>,
    ignore: Ignore,
    chest: [StateId; 4],
    air: StateId,
    foundation: StateId,
    states: states::States,
}

impl MansionBlocks {
    /// Bind all stock woodland mansion templates.
    ///
    /// # Errors
    /// Returns an error for invalid templates, markers or block definitions.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        const PREFIX: &str = "woodland_mansion/";
        let ids: Vec<_> = data
            .paths()
            .filter_map(|path| {
                let id = path
                    .strip_prefix("data/minecraft/structure/")?
                    .strip_suffix(".nbt")?;
                id.starts_with(PREFIX).then_some(id)
            })
            .collect();
        let prepared = Prepared::load_many(data, registry, &ids)?;
        let mut templates = BTreeMap::new();
        for (id, template) in ids.into_iter().zip(prepared) {
            templates.insert(
                id.trim_start_matches(PREFIX).into(),
                Resource::new(template)?,
            );
        }
        let state = |name| registry.default_state(name).ok_or(Error::Field(name));
        let chest = |facing| {
            crate::feature_values::replace(registry, state("chest")?, "facing", facing)
                .map_err(Error::from)
        };
        Ok(Self {
            difficulty: Difficulty::default(),
            templates,
            ignore: Ignore::new(registry, "minecraft:block_ignore", &["structure_block"])?,
            chest: [
                chest("north")?,
                chest("east")?,
                chest("south")?,
                chest("west")?,
            ],
            air: state("air")?,
            foundation: state("cobblestone")?,
            states: states::States::load(data, registry)?,
        })
    }

    /// Place one linked start in a target, then extend its foundations. Supply
    /// the structure slot stream and access to the distinct live region stream.
    /// The sink receives effects in placement order, including one per resident.
    ///
    /// # Errors
    /// Rejects malformed starts, missing world context and failed writes or
    /// effects. Earlier mutations and draws are visible after failure.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut Random,
        mut region: impl FnMut(&mut W) -> &mut Xoroshiro,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if start.structure() != "minecraft:mansion" {
            return Err(Error::Field("mansion start"));
        }
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(decoration::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk.map(|v| v * 16);
        let clip = Bounds {
            min: [x, -63, z],
            max: [x + 15, 319, z + 15],
        };
        let base = start.bounds().min[1];
        if !(-63..=319).contains(&base) {
            return Err(Error::Field("mansion floor"));
        }
        let mut covered = [[false; 16]; 16];
        for child in start.children() {
            let bounds = piece_bounds(child)?;
            if (0..3).any(|i| bounds.min[i] > clip.max[i] || bounds.max[i] < clip.min[i]) {
                continue;
            }
            if bounds.min[1] == base {
                cover(&mut covered, clip, bounds);
            }
            let id = text(child, "Template")?;
            let piece = self
                .templates
                .get(id)
                .ok_or_else(|| Error::MissingTemplate(id.into()))?;
            let settings = Settings {
                transform: transform(child)?,
                clip: Some(clip),
                palette: PaletteSource::Origin,
                waterlogging: true,
                ignore_entities: true,
                known_shape: false,
            };
            if piece
                .template
                .place(world, settings, random, &mut [&mut &self.ignore], &mut sink)?
            {
                for &(position, marker) in &piece.markers {
                    let at = settings.transform.block(position)?;
                    if (0..3).all(|i| (clip.min[i]..=clip.max[i]).contains(&at[i])) {
                        marker.apply(
                            self,
                            world,
                            (at, settings.transform.rotation),
                            random,
                            &mut region,
                            &mut sink,
                        )?;
                    }
                }
            }
        }
        self.support(world, clip, base, &covered)
    }

    fn support(
        &self,
        world: &mut impl OreWorld,
        clip: Bounds,
        base: i32,
        covered: &[[bool; 16]; 16],
    ) -> Result<(), Error> {
        let info = |world: &dyn OreWorld, at| -> Result<_, Error> {
            let state = world.block(at).ok_or(decoration::Error::MissingBlock(at))?;
            Ok(self.states.get(state)?)
        };
        for (x, row) in (clip.min[0]..=clip.max[0]).zip(covered) {
            for (z, &inside) in (clip.min[2]..=clip.max[2]).zip(row) {
                if !inside || info(world, [x, base, z])?.has(states::AIR) {
                    continue;
                }
                for y in (-63..base).rev() {
                    let at = [x, y, z];
                    let block = info(world, at)?;
                    if !block.has(states::AIR) && !block.has(states::LIQUID) {
                        break;
                    }
                    world.set_block(at, self.foundation)?;
                }
            }
        }
        Ok(())
    }
}

fn cover(covered: &mut [[bool; 16]; 16], clip: Bounds, bounds: Bounds) {
    for (x, row) in (clip.min[0]..=clip.max[0]).zip(covered) {
        if !(bounds.min[0]..=bounds.max[0]).contains(&x) {
            continue;
        }
        for (z, inside) in (clip.min[2]..=clip.max[2]).zip(row) {
            *inside |= (bounds.min[2]..=bounds.max[2]).contains(&z);
        }
    }
}

fn piece_bounds(child: &Compound) -> Result<Bounds, Error> {
    if text(child, "id")? != "minecraft:wmp" {
        return Err(Error::Field("mansion piece"));
    }
    let Some(Tag::IntArray(bb)) = child.get("BB") else {
        return Err(Error::Field("BB"));
    };
    let [min_x, min_y, min_z, max_x, max_y, max_z] = bb.as_slice() else {
        return Err(Error::Field("BB"));
    };
    if min_x > max_x || min_y > max_y || min_z > max_z {
        return Err(Error::Field("BB"));
    }
    Ok(Bounds {
        min: [*min_x, *min_y, *min_z],
        max: [*max_x, *max_y, *max_z],
    })
}

fn transform(child: &Compound) -> Result<Transform, Error> {
    let rotation = match text(child, "Rot")? {
        "NONE" => Rotation::None,
        "CLOCKWISE_90" => Rotation::Clockwise90,
        "CLOCKWISE_180" => Rotation::Clockwise180,
        "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
        _ => return Err(Error::Field("Rot")),
    };
    let mirror = match text(child, "Mi")? {
        "NONE" => Mirror::None,
        "LEFT_RIGHT" => Mirror::LeftRight,
        "FRONT_BACK" => Mirror::FrontBack,
        _ => return Err(Error::Field("Mi")),
    };
    let field = |key| {
        child
            .get(key)
            .and_then(Tag::as_int)
            .ok_or(Error::Field(key))
    };
    Ok(Transform {
        origin: [field("TPX")?, field("TPY")?, field("TPZ")?],
        mirror,
        rotation,
        ..Transform::default()
    })
}
