//! Interpret the pinned Overworld, Nether and End placement chains.

mod layers;
mod nested;
mod predicates;
mod providers;
pub(crate) mod states;
#[cfg(test)]
mod tests;

use super::{Decoration, Entry, Error, Kind};
use crate::extensions::Temperature;
use crate::heightmaps::Kind as HeightKind;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
pub(crate) use nested::Nested;
use nested::{Cuboid, Pattern};
use predicates::{Predicate, Scan};
use providers::{Count, Height, NoiseCount, Offset, integer};
use serde_json::Value;
use states::States;
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;

/// A column height requested by a placement modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeightSource {
    /// World generation surface, `WORLD_SURFACE_WG`.
    WorldSurfaceWg,
    /// World generation floor, `OCEAN_FLOOR_WG`.
    OceanFloorWg,
    /// A live map used for the full chunk.
    Live(HeightKind),
}

impl HeightSource {
    fn parse(value: &Value) -> Result<Self, Error> {
        match value.as_str() {
            Some("WORLD_SURFACE_WG") => Ok(Self::WorldSurfaceWg),
            Some("OCEAN_FLOOR_WG") => Ok(Self::OceanFloorWg),
            Some(name) => HeightKind::ALL
                .into_iter()
                .find(|kind| kind.key() == name)
                .map(Self::Live)
                .ok_or(Error::Field("heightmap")),
            None => Err(Error::Field("heightmap")),
        }
    }
}

/// Reads required by the supported modifiers. The callback in
/// [`Modifiers::visit`] can update this same context between candidates.
pub trait PlacementContext {
    /// Namespaced block biome at an absolute X, Y, Z, including positions
    /// outside the build height. Return `None` if unavailable.
    fn biome(&self, at: [i32; 3]) -> Option<&str>;

    /// First free absolute Y for the X, Z column, in `-64..=320`.
    /// Return `None` if the map or column is unavailable.
    fn height(&self, source: HeightSource, column: [i32; 2]) -> Option<i32>;

    /// Live state at absolute X, Y, Z. Supply void air outside build height
    /// and `None` if a required column cannot be read. The lightweight
    /// [`Modifiers::overworld`] catalog never calls this method.
    fn block(&self, _at: [i32; 3]) -> Option<StateId> {
        None
    }
}

#[derive(Debug)]
enum Modifier {
    Biome,
    Count(Count),
    Noise(NoiseCount),
    Filter(Predicate),
    Scan(Box<Scan>),
    HeightRange(Height),
    Heightmap(HeightSource),
    InSquare,
    Fixed([i32; 3]),
    Chance(f32),
    Cuboid(Cuboid),
    Choose(Vec<[Offset; 3]>),
    Offset([Offset; 3]),
    Rarity(u16),
    Relative(HeightSource, i32, i32),
    Water(i32),
}

impl Modifier {
    fn axes(value: &Value) -> Result<[Offset; 3], Error> {
        if value["type"] != "minecraft:offset" {
            return Err(Error::Field("nested offset"));
        }
        Ok([
            Offset::parse(&value["x"])?,
            Offset::parse(&value["y"])?,
            Offset::parse(&value["z"])?,
        ])
    }

    fn parse(value: &Value, blocks: Option<&BlockRegistry>) -> Result<Self, Error> {
        let registry = || blocks.ok_or(Error::Field("placement block registry"));
        let field = |name: &str, default| value.get(name).map_or(Ok(default), integer);
        match value["type"].as_str() {
            Some("minecraft:biome") => Ok(Self::Biome),
            Some("minecraft:count") => Count::parse(&value["count"]).map(Self::Count),
            Some("minecraft:noise_based_count" | "minecraft:noise_threshold_count") => {
                NoiseCount::parse(value).map(Self::Noise)
            }
            Some("minecraft:block_predicate_filter") => {
                Predicate::parse(&value["predicate"], registry()?).map(Self::Filter)
            }
            Some("minecraft:environment_scan") => Scan::parse(value, registry()?)
                .map(Box::new)
                .map(Self::Scan),
            Some("minecraft:height_range") => {
                Height::parse(&value["height"]).map(Self::HeightRange)
            }
            Some("minecraft:heightmap") => {
                HeightSource::parse(&value["heightmap"]).map(Self::Heightmap)
            }
            Some("minecraft:in_square") => Ok(Self::InSquare),
            Some("minecraft:fixed_placement") => {
                let Some([position]) = value["positions"].as_array().map(Vec::as_slice) else {
                    return Err(Error::Field("single fixed position"));
                };
                let Some([x, y, z]) = position.as_array().map(Vec::as_slice) else {
                    return Err(Error::Field("fixed coordinates"));
                };
                let pos = [integer(x)?, integer(y)?, integer(z)?];
                if !(0..256).contains(&pos[1])
                    || [pos[0], pos[2]]
                        .into_iter()
                        .any(|n| !(-30_000_000..30_000_000).contains(&n))
                {
                    return Err(Error::Field("fixed position bounds"));
                }
                Ok(Self::Fixed(pos))
            }
            Some("minecraft:offset") => Self::axes(value).map(Self::Offset),
            Some("minecraft:cuboid") => Cuboid::parse(value).map(Self::Cuboid),
            Some("minecraft:random_chance") => nested::chance(&value["chance"]).map(Self::Chance),
            Some("minecraft:randomly_selected") => {
                let choices = value["placements"]
                    .as_array()
                    .filter(|v| (1..=16).contains(&v.len()))
                    .ok_or(Error::Field("placement choices"))?;
                Ok(Self::Choose(
                    choices.iter().map(Self::axes).collect::<Result<_, _>>()?,
                ))
            }
            Some("minecraft:rarity_filter") => u16::try_from(integer(&value["chance"])?)
                .ok()
                .filter(|chance| *chance != 0)
                .map(Self::Rarity)
                .ok_or(Error::Field("rarity_filter.chance")),
            Some("minecraft:surface_relative_threshold_filter") => Ok(Self::Relative(
                HeightSource::parse(&value["heightmap"])?,
                field("min_inclusive", i32::MIN)?,
                field("max_inclusive", i32::MAX)?,
            )),
            Some("minecraft:surface_water_depth_filter") => {
                Ok(Self::Water(integer(&value["max_water_depth"])?))
            }
            _ => Err(Error::Field("placement modifier")),
        }
    }

    /// Resolve all draws for this stage before visiting child positions.
    fn apply(
        &self,
        state: &Traversal<'_, impl PlacementContext>,
        at: &mut [i32; 3],
        random: &mut Random,
    ) -> Result<Pattern, Error> {
        let [x, y, z] = *at;
        let height = |source| state.height(source, [x, z]);
        let keep = match self {
            Self::Biome => {
                let name = state.context.biome(*at).ok_or(Error::MissingBiome(*at))?;
                let mask = state
                    .catalog
                    .schedule
                    .masks
                    .get(name)
                    .ok_or_else(|| Error::Biome(name.to_owned()))?;
                mask & state.chain.biomes != 0
            }
            Self::Count(source) => return source.sample(random).map(Pattern::Repeat),
            Self::Noise(source) => {
                return source
                    .sample(&state.full()?.noise, x, z)
                    .map(Pattern::Repeat);
            }
            Self::Chance(probability) => random.next_float() < *probability,
            Self::Cuboid(shape) => return shape.sample(random),
            Self::Choose(choices) => {
                let len =
                    i32::try_from(choices.len()).map_err(|_| Error::Field("placement choices"))?;
                let index = random.next_int_bound(len)?.cast_unsigned() as usize;
                for (coordinate, axis) in at.iter_mut().zip(&choices[index]) {
                    *coordinate += axis.sample(random)?;
                }
                true
            }
            Self::Filter(predicate) => predicate.test(state, *at)?,
            Self::Scan(scan) => scan.apply(state, at)?,
            Self::HeightRange(source) => {
                at[1] = source.sample(random)?;
                true
            }
            Self::Heightmap(source) => {
                at[1] = height(*source)?;
                at[1] > state.chain.min_y
            }
            Self::Fixed(pos) => {
                *at = *pos;
                x >> 4 == pos[0] >> 4 && z >> 4 == pos[2] >> 4
            }
            Self::InSquare => {
                at[0] += random.next_int_bound(16)?;
                at[2] += random.next_int_bound(16)?;
                true
            }
            Self::Offset(axes) => {
                for (coordinate, axis) in at.iter_mut().zip(axes) {
                    *coordinate += axis.sample(random)?;
                }
                true
            }
            Self::Rarity(chance) => random.next_float() < 1.0 / f32::from(*chance),
            Self::Relative(source, lower, upper) => {
                let delta = i64::from(y) - i64::from(height(*source)?);
                (i64::from(*lower)..=i64::from(*upper)).contains(&delta)
            }
            Self::Water(limit) => {
                let floor = height(HeightSource::Live(HeightKind::OceanFloor))?;
                let surface = height(HeightSource::Live(HeightKind::WorldSurface))?;
                surface - floor <= *limit
            }
        };
        Ok(Pattern::Repeat(i32::from(keep)))
    }
}

#[derive(Debug)]
struct Chain {
    feature: String,
    biomes: u64,
    modifiers: Result<Vec<Modifier>, String>,
    min_y: i32,
    layers: Option<layers::Layers>,
}

impl Chain {
    fn parse(value: &Value, biomes: u64, blocks: Option<&BlockRegistry>) -> Result<Self, Error> {
        let feature = value["feature"]
            .as_str()
            .ok_or(Error::Field("feature"))?
            .to_owned();
        Self::compile(value, feature, biomes, blocks)
    }

    fn compile(
        value: &Value,
        feature: String,
        biomes: u64,
        blocks: Option<&BlockRegistry>,
    ) -> Result<Self, Error> {
        let list = value["placement"]
            .as_array()
            .filter(|list| list.len() <= 8)
            .ok_or(Error::Field("placement"))?;
        let unsupported = list
            .iter()
            .filter_map(|item| item["type"].as_str())
            .find(|name| {
                matches!(
                    *name,
                    "minecraft:noise_based_count"
                        | "minecraft:noise_threshold_count"
                        | "minecraft:block_predicate_filter"
                        | "minecraft:environment_scan"
                )
            });
        let modifiers = if let Some(name) = unsupported.filter(|_| blocks.is_none()) {
            Err(name.to_owned())
        } else {
            let chain = list
                .iter()
                .map(|m| Modifier::parse(m, blocks))
                .collect::<Result<Vec<_>, _>>()?;
            let attempts = chain.iter().try_fold(1_i32, |limit, m| match m {
                Modifier::Count(source) => limit.checked_mul(source.max()),
                Modifier::Noise(source) => limit.checked_mul(source.limit()),
                Modifier::Cuboid(_) => limit.checked_mul(216),
                _ => Some(limit),
            });
            if !matches!(attempts, Some(0..=4096)) {
                return Err(Error::Field("placement count product"));
            }
            Ok(chain)
        };
        Ok(Self {
            feature,
            biomes,
            modifiers,
            min_y: -64,
            layers: None,
        })
    }
}

struct Traversal<'a, C> {
    chain: &'a Chain,
    catalog: &'a Modifiers,
    context: &'a mut C,
}

impl<C: PlacementContext> Traversal<'_, C> {
    fn height(&self, source: HeightSource, column: [i32; 2]) -> Result<i32, Error> {
        self.context
            .height(source, column)
            .filter(|y| (-64..=320).contains(y))
            .ok_or(Error::MissingHeight(source, column))
    }

    fn full(&self) -> Result<&Full, Error> {
        self.catalog
            .full
            .as_deref()
            .ok_or(Error::Field("full placement context"))
    }

    // The stock placer uses a stack. These chains have at most eight stages,
    // so recurse over the slice without allocating a queue of positions.
    fn visit<E: From<Error>>(
        &mut self,
        modifiers: &[Modifier],
        mut at: [i32; 3],
        random: &mut Random,
        place: &mut impl FnMut(&mut C, &str, [i32; 3], &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E> {
        let Some((first, rest)) = modifiers.split_first() else {
            return place(self.context, &self.chain.feature, at, random);
        };
        let pattern = first.apply(self, &mut at, random)?;
        let mut success = false;
        match pattern {
            Pattern::Repeat(count) => {
                for _ in 0..count {
                    success |= self.visit(rest, at, random, place)?;
                }
            }
            Pattern::Faces(size) => {
                for pos in nested::faces(at, size) {
                    success |= self.visit(rest, pos, random, place)?;
                }
            }
        }
        Ok(success)
    }
}

/// Compiled placement chains and the matching dimension schedule.
#[derive(Debug)]
pub struct Modifiers {
    schedule: Decoration,
    chains: BTreeMap<String, Chain>,
    full: Option<Box<Full>>,
}

#[derive(Debug)]
struct Full {
    noise: Temperature,
    states: States,
}

impl Modifiers {
    /// Compile the 105 chains in the lightweight, report-free profile.
    /// For all 197 chains use [`Self::with_blocks`].
    ///
    /// # Errors
    ///
    /// Rejects malformed schedules, resources or supported provider values.
    pub fn overworld(data: &DataPack) -> Result<Self, Error> {
        Self::compile(data, None)
    }

    /// Compile all 197 top-level Overworld placement chains from verified
    /// resources and the block registry from the same cache.
    ///
    /// # Errors
    ///
    /// Rejects missing block data, malformed tags and unsupported providers.
    pub fn with_blocks(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        Self::compile(data, Some(blocks))
    }

    /// Compile the normal End placement chains, including the fixed platform.
    ///
    /// # Errors
    /// Rejects missing resources or unsupported placement definitions.
    pub fn end(data: &DataPack) -> Result<Self, Error> {
        Self::dimension(data, Decoration::end(data)?, None, 0)
    }

    fn compile(data: &DataPack, blocks: Option<&BlockRegistry>) -> Result<Self, Error> {
        Self::dimension(data, Decoration::overworld(data)?, blocks, -64)
    }

    fn dimension(
        data: &DataPack,
        schedule: Decoration,
        blocks: Option<&BlockRegistry>,
        min_y: i32,
    ) -> Result<Self, Error> {
        let mut chains = BTreeMap::new();
        for slot in schedule.slots.iter().filter(|s| s.kind == Kind::Feature) {
            let value = data.worldgen("placed_feature", &slot.id)?;
            let mut chain = Chain::parse(&value, slot.biomes, blocks)?;
            chain.min_y = min_y;
            chains.insert(slot.id.clone(), chain);
        }
        let full = if let Some(registry) = blocks {
            Some(Box::new(Full {
                noise: Temperature::new()?,
                states: States::load(data, registry)?,
            }))
        } else {
            None
        };
        Ok(Self {
            schedule,
            chains,
            full,
        })
    }

    /// The schedule from which to select entries.
    #[must_use]
    pub fn schedule(&self) -> &Decoration {
        &self.schedule
    }

    /// Resolve a top-level placed feature ID to the configured feature
    /// passed to the terminal callback, before consuming any random draws.
    #[must_use]
    pub fn configured_id(&self, placed: &str) -> Option<&str> {
        self.chains.get(placed).map(|chain| chain.feature.as_str())
    }

    /// Does this top-level placed feature have a complete modifier chain?
    /// This does not imply the underlying configured feature is implemented.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.chains.get(id).is_some_and(|c| c.modifiers.is_ok())
    }

    /// Reseed the shared chunk stream for this feature slot and visit its
    /// candidate positions depth first. The callback receives the configured
    /// feature ID and absolute block X, Y, Z. It can consume additional draws
    /// and change the world before the next candidate. Success is the OR of
    /// all callback results, without short-circuiting.
    ///
    /// Pass the chunk X, Z of the slot's original plan. Use the same random
    /// wrapper across all slots of a chunk to preserve the Gaussian cache.
    ///
    /// ```no_run
    /// use crabgen_java_26_4::decoration::{Entry, Error, Modifiers, PlacementContext};
    /// use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
    ///
    /// fn positions(
    ///     catalog: &Modifiers, entry: Entry<'_>, chunk: [i32; 2],
    ///     random: &mut WorldgenRandom<Xoroshiro>, world: &mut impl PlacementContext,
    /// ) -> Result<Vec<[i32; 3]>, Error> {
    ///     let mut points = Vec::new();
    ///     // An observational callback. A real feature may consume more draws.
    ///     catalog.visit(entry, chunk, random, world, |_, _, at, _| {
    ///         points.push(at);
    ///         Ok::<_, Error>(false)
    ///     })?;
    ///     Ok(points)
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Rejects unsupported or unknown features, structure entries and invalid
    /// chunks before reseeding. Missing reads and callback errors stop the
    /// traversal immediately. Earlier callback effects remain visible.
    pub fn visit<C: PlacementContext, E: From<Error>>(
        &self,
        entry: Entry<'_>,
        chunk: [i32; 2],
        random: &mut Random,
        context: &mut C,
        mut place: impl FnMut(&mut C, &str, [i32; 3], &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk).into());
        }
        let chain = self
            .chains
            .get(entry.id)
            .filter(|_| entry.kind == Kind::Feature)
            .ok_or_else(|| Error::Feature(entry.id.to_owned()))?;
        let modifiers = chain
            .modifiers
            .as_ref()
            .map_err(|name| Error::Unsupported(name.clone(), entry.id.to_owned()))?;
        let [x, z] = chunk.map(|c| 16 * c);
        random.set_seed(entry.seed);
        let mut traversal = Traversal {
            chain,
            catalog: self,
            context,
        };
        if let Some(layers) = &chain.layers {
            let mut placed = false;
            for pos in layers.positions(&traversal, [x, z], random)? {
                placed |= traversal.visit(modifiers, pos, random, &mut place)?;
            }
            Ok(placed)
        } else {
            traversal.visit(modifiers, [x, chain.min_y, z], random, &mut place)
        }
    }
}
