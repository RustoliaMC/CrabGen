//! Normal Nether fossils, dried ghasts and ruined portals.
//!
//! Cache starts by owner using [`NetherRuins::generate`]. Resolve the
//! fossil terrain effects before generation, then apply linked starts in
//! their two independent structure slots. No piece state changes on placement.

mod fossils;
mod place;
#[cfg(test)]
mod tests;

use crate::{
    beardifier::{self, Adjustment, Rigid},
    nether::{self, Terrain},
    pieces::{self, Generated},
    placement::{self, RandomSpread},
    ruined_portal_blocks::RuinedPortalBlocks,
    template_blocks::{self, Ignore, Prepared},
    templates::{self, Bounds, Rotation, Transform},
};
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::portals;
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use std::collections::BTreeMap;

type Random = WorldgenRandom<LegacyRandom>;

/// Nether fossil structure key.
pub const FOSSIL: &str = "minecraft:nether_fossil";
/// Nether variant of the ruined portal structure.
pub const PORTAL: &str = "minecraft:ruined_portal_nether";

/// Invalid profile or failed layout or placement.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Failed to read the prepared cache.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Unsupported structure spread or biome tag.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Invalid raw Nether column.
    #[error(transparent)]
    Terrain(#[from] nether::Error),
    /// Invalid template, rotation or bounds.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// Invalid Nether portal geometry or setup.
    #[error(transparent)]
    Portal(#[from] portals::Error),
    /// Invalid material or template placement.
    #[error(transparent)]
    Blocks(#[from] template_blocks::Error),
    /// Invalid density piece bounds.
    #[error(transparent)]
    Bounds(#[from] beardifier::InvalidBox),
    /// Invalid random bound.
    #[error(transparent)]
    Draw(#[from] InvalidBound),
    /// Invalid structure setting or payload.
    #[error("invalid Nether ruin field {0}")]
    Field(&'static str),
}

/// Immutable rules for one normal Nether world.
#[derive(Debug)]
pub struct NetherRuins<'a> {
    source: &'a Terrain,
    fossils: RandomSpread,
    portals: RandomSpread,
    geometry: portals::Geometry,
    setup: portals::Setup,
    portal_blocks: RuinedPortalBlocks,
    bones: BTreeMap<String, Prepared>,
    ignore: Ignore,
    valley: nether::BiomeId,
    ghasts: [StateId; 4],
    air: [StateId; 3],
    lava: StateId,
    solid: StateId,
}

impl<'a> NetherRuins<'a> {
    /// Load the two structure sets and bind their stock palettes.
    ///
    /// # Errors
    /// Rejects incompatible settings, missing resources or invalid states.
    pub fn new(data: &DataPack, source: &'a Terrain) -> Result<Self, Error> {
        if data.version() != "26.4" || data.data_version() != crabgen_data::DATA_VERSION {
            return Err(Error::Field("DataVersion"));
        }
        let blocks = source.blocks();
        let spread = |name| -> Result<RandomSpread, Error> {
            let set = data.worldgen("structure_set", name)?;
            Ok(RandomSpread::load(data, name, &set["placement"])?)
        };
        let fossil = data.worldgen("structure", FOSSIL)?;
        if fossil["type"] != FOSSIL
            || fossil["terrain_adaptation"] != "beard_thin"
            || fossil["height"]
                != serde_json::json!({"type":"minecraft:uniform","min_inclusive":{"absolute":32},"max_inclusive":{"below_top":2}})
            || fossil["biomes"] != "#minecraft:has_structure/nether_fossil"
        {
            return Err(Error::Field("fossil"));
        }
        let names = placement::biomes(data, "#minecraft:has_structure/nether_fossil")?;
        if names.len() != 1 || !names.contains("minecraft:soul_sand_valley") {
            return Err(Error::Field("fossil biome"));
        }
        let portal = data.worldgen("structure", PORTAL)?;
        let Some([setup]) = portal["setups"].as_array().map(Vec::as_slice) else {
            return Err(Error::Field("portal setups"));
        };
        if setup["placement"] != "in_nether"
            || setup["replace_with_blackstone"] != true
            || setup["air_pocket_probability"] != 0.0
            || portal["biomes"] != "#minecraft:has_structure/ruined_portal_nether"
            || placement::biomes(data, "#minecraft:has_structure/ruined_portal_nether")?
                != placement::biomes(data, "#minecraft:is_nether")?
        {
            return Err(Error::Field("portal setup"));
        }
        let state = |id| blocks.default_state(id).ok_or(Error::Field(id));
        let ids = (1..=14)
            .map(|i| format!("minecraft:nether_fossils/fossil_{i}"))
            .collect::<Vec<_>>();
        let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
        let prepared = Prepared::load_many(data, blocks, &refs)?;
        let mut ghasts = [state("dried_ghast")?; 4];
        for (ghast, facing) in ghasts.iter_mut().zip(["north", "east", "south", "west"]) {
            *ghast = crate::feature_values::replace(blocks, *ghast, "facing", facing)
                .map_err(template_blocks::Error::from)?;
        }
        Ok(Self {
            source,
            fossils: spread("minecraft:nether_fossils")?,
            portals: spread(portals::SET)?,
            geometry: portals::Geometry::load(data, blocks)?,
            setup: portals::Setup::load(setup)?,
            portal_blocks: RuinedPortalBlocks::load(data, blocks, true)?,
            bones: ids.into_iter().zip(prepared).collect(),
            ignore: Ignore::new(
                blocks,
                "minecraft:block_ignore",
                &["structure_block", "air"],
            )?,
            valley: source
                .biomes()
                .id("minecraft:soul_sand_valley")
                .ok_or(Error::Field("soul sand valley"))?,
            ghasts,
            air: [state("air")?, state("cave_air")?, state("void_air")?],
            lava: state("lava")?,
            solid: state("netherrack")?,
        })
    }

    /// Generate starts owned by exactly this chunk. The two independent
    /// placement sets can both succeed.
    ///
    /// # Errors
    /// Rejects unsupported coordinates, settings or layout operations.
    pub fn generate(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        validate(chunk)?;
        let mut results = Vec::new();
        let seed = self.source.seed();
        if self.fossils.accepts(seed, chunk)?
            && let Some(start) = self.fossil(chunk)?
        {
            results.push(start);
        }
        if self.portals.accepts(seed, chunk)? {
            results.push(self.portal(chunk)?);
        }
        Ok(results)
    }

    /// Gather possible reference sources in the eight-chunk halo.
    /// For many targets, reuse [`Self::generate`] results by owner instead.
    ///
    /// # Errors
    /// Rejects invalid target, spread or terrain input.
    pub fn nearby(&self, target: [i32; 2]) -> Result<Vec<Generated>, Error> {
        validate(target)?;
        let mut results = Vec::new();
        for grid in [&self.fossils, &self.portals] {
            let step = grid.spacing();
            let [xs, zs] = target.map(|v| (v - 8).div_euclid(step)..=(v + 8).div_euclid(step));
            for x in xs {
                for z in zs.clone() {
                    let owner = grid
                        .candidate(self.source.seed(), [x * step, z * step])?
                        .position;
                    if owner[0].abs_diff(target[0]) > 8
                        || owner[1].abs_diff(target[1]) > 8
                        || validate(owner).is_err()
                    {
                        continue;
                    }
                    if grid.id() == portals::SET {
                        results.push(self.portal(owner)?);
                    } else if let Some(start) = self.fossil(owner)? {
                        results.push(start);
                    }
                }
            }
        }
        Ok(results)
    }

    fn random(&self, [x, z]: [i32; 2]) -> Random {
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.source.seed(), x, z);
        random
    }

    fn portal(&self, chunk: [i32; 2]) -> Result<Generated, Error> {
        // Every Overworld alternative is ineligible. The Nether setup has
        // weight one and a zero air-pocket probability. Retry selection
        // uses a separate stream, so the shape sees the original seed.
        let mut random = self.random(chunk);
        let (shape, mut transform) = self.geometry.draw(chunk, &mut random)?;
        let bounds = transform.bounds(shape.size)?;
        let initial = if random.next_float() < 0.5 {
            27 + random.next_int_bound(3)?
        } else {
            29 + random.next_int_bound(72)?
        };
        let mut columns = Vec::with_capacity(4);
        for z in [bounds.min[2], bounds.max[2]] {
            for x in [bounds.min[0], bounds.max[0]] {
                columns.push(self.source.base_column([x, z])?);
            }
        }
        let mut y = initial;
        while y > 15 {
            if columns
                .iter()
                .filter(|column| !self.air.contains(&column[y.cast_unsigned() as usize]))
                .count()
                >= 3
            {
                break;
            }
            y -= 1;
        }
        transform.origin[1] = y;
        let bounds = transform.bounds(shape.size)?;
        let child = self.setup.tag(false, shape, transform, bounds);
        Ok(Generated::new(chunk, PORTAL.into(), bounds, vec![child]))
    }
}

fn validate(chunk: [i32; 2]) -> Result<(), Error> {
    if chunk
        .into_iter()
        .all(|c| (-1_874_999..=1_874_998).contains(&c))
    {
        Ok(())
    } else {
        Err(nether::Error::Chunk(chunk).into())
    }
}

/// Return the ordered fossil density boxes for a specific target.
/// The reference box extends twelve blocks past the actual piece.
/// Ruined portals do not adjust density.
///
/// # Errors
/// Rejects an invalid chunk or malformed fossil bounds.
pub fn influences(chunk: [i32; 2], starts: &[Generated]) -> Result<Vec<Rigid>, Error> {
    validate(chunk)?;
    pieces::linked(chunk, starts, FOSSIL)
        .into_iter()
        .map(|start| {
            let bounds = fossils::piece_bounds(start)?;
            Ok(Rigid::new(
                bounds.min,
                bounds.max,
                Adjustment::BeardThin,
                0,
            )?)
        })
        .collect()
}
