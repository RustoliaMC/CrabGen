//! Java 26.4 End city spread, terrain checks and recursive piece layout.
//!
//! Use [`Cities::nearby`] for a single reference neighborhood or
//! [`Cities::generate`] to cache accepted starts for a whole area. Assemble
//! each chunk's NBT through [`crate::pieces::structures`].

mod layout;
#[cfg(test)]
mod tests;

use crate::{
    end::{self, BiomeId, Terrain, Worker},
    pieces::Generated,
    placement::{self, RandomSpread},
    templates::{self, Rotation, Template},
};
use crabgen_data::DataPack;
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use std::collections::{BTreeMap, BTreeSet};

/// Stock End city structure identifier.
pub const ID: &str = "minecraft:end_city";
const SET: &str = "minecraft:end_cities";
type Random = WorldgenRandom<LegacyRandom>;

/// Invalid input for the city placement pass.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required cache entry is unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The random spread definition or query is invalid.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// The End biome or height query failed.
    #[error(transparent)]
    Terrain(#[from] end::Error),
    /// Invalid template or orientation.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A random draw had an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The pinned city settings are incomplete or unsupported.
    #[error("invalid End city input {0}")]
    Profile(&'static str),
    /// The worker belongs to a different world seed.
    #[error("End city terrain worker has a different seed")]
    Seed,
}

/// World-specific city settings. Temporary layout and ship state are local
/// to each start, including when several workers share this table.
#[derive(Debug)]
pub struct Cities {
    seed: i64,
    spread: RandomSpread,
    allowed: BTreeSet<BiomeId>,
    sizes: BTreeMap<String, [i32; 3]>,
}

impl Cities {
    /// Load city settings and piece sizes from the same cache as the terrain.
    ///
    /// # Errors
    ///
    /// Rejects invalid stock settings, unknown biome keys or missing resources.
    pub fn new(data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        let set = data.worldgen("structure_set", SET)?;
        if set["structures"] != serde_json::json!([{"structure":ID,"weight":1}]) {
            return Err(Error::Profile("end_cities"));
        }
        let spread = RandomSpread::load(data, SET, &set["placement"])?;
        let structure = data.worldgen("structure", ID)?;
        if structure["type"] != ID
            || structure["step"] != "surface_structures"
            || structure.get("terrain_adaptation").is_some()
        {
            return Err(Error::Profile("end_city"));
        }
        let names = structure["biomes"]
            .as_str()
            .ok_or(Error::Profile("city biomes"))?;
        let allowed = placement::biomes(data, names)?
            .into_iter()
            .map(|name| {
                terrain
                    .biomes()
                    .id(&name)
                    .ok_or(Error::Profile("city biome"))
            })
            .collect::<Result<_, _>>()?;
        let mut sizes = BTreeMap::new();
        for path in data.paths() {
            if let Some(name) = path
                .strip_prefix("data/minecraft/structure/end_city/")
                .and_then(|s| s.strip_suffix(".nbt"))
            {
                let template = Template::load(data, terrain.blocks(), &format!("end_city/{name}"))?;
                sizes.insert(name.to_owned(), template.size());
            }
        }
        if sizes.is_empty() {
            return Err(Error::Profile("end_city templates"));
        }
        Ok(Self {
            seed: terrain.seed(),
            spread,
            allowed,
            sizes,
        })
    }

    /// Return the nominated chunk in the placement cell containing `position`.
    /// A nominated chunk must still pass terrain and biome checks.
    ///
    /// # Errors
    ///
    /// Rejects a grid query that cannot fit in signed chunk coordinates.
    pub fn candidate(&self, position: [i32; 2]) -> Result<[i32; 2], Error> {
        Ok(self.spread.candidate(self.seed, position)?.position)
    }

    /// Build the complete ordered piece list for an exact owner chunk.
    /// Returns `None` for a failed placement, biome or height check.
    ///
    /// # Errors
    ///
    /// Rejects invalid world coordinates, inconsistent seeds and invalid layouts.
    pub fn generate(
        &self,
        worker: &mut Worker<'_>,
        position: [i32; 2],
    ) -> Result<Option<Generated>, Error> {
        let Some((at, rotation, mut random)) = self.start(worker, position)? else {
            return Ok(None);
        };
        Ok(Some(layout::generate(self, at, rotation, &mut random)?))
    }

    fn start(
        &self,
        worker: &mut Worker<'_>,
        position: [i32; 2],
    ) -> Result<Option<([i32; 3], Rotation, Random)>, Error> {
        self.validate(worker, position)?;
        let [x, z] = position;
        if !self.spread.accepts(self.seed, position)?
            || !self.allowed.contains(&worker.noise_section([x, 0, z])?[0])
        {
            return Ok(None);
        }
        let (rotation, random) = self.stream(position)?;
        let [origin, along_z, along_x, opposite] = worker.city_heights(position, rotation)?;
        let y = origin.min(along_z).min(along_x).min(opposite);
        Ok((y >= 60).then_some(([x * 16 + 7, y, z * 16 + 7], rotation, random)))
    }

    fn stream(&self, [x, z]: [i32; 2]) -> Result<(Rotation, Random), Error> {
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, x, z);
        let rotation = match random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        };
        Ok((rotation, random))
    }

    /// Find the first fresh city owner in stock spread-ring scan order.
    /// `radius` counts placement cells, starting at the query's own cell.
    ///
    /// # Errors
    ///
    /// Rejects an out-of-bounds query, mismatched seed or failed terrain check.
    pub fn locate(
        &self,
        worker: &mut Worker<'_>,
        position: [i32; 2],
        radius: u16,
    ) -> Result<Option<[i32; 2]>, Error> {
        self.validate(worker, position)?;
        let [x, z] = position;
        let step = self.spread.spacing();
        for ring in 0..=i32::from(radius) {
            for dx in -ring..=ring {
                let stride = if dx.abs() == ring {
                    1
                } else {
                    (2 * ring).cast_unsigned() as usize
                };
                for dz in (-ring..=ring).step_by(stride) {
                    let owner = self.candidate([x + dx * step, z + dz * step])?;
                    if valid(owner) && self.start(worker, owner)?.is_some() {
                        return Ok(Some(owner));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Enumerate all potentially referenced city starts in the eight-chunk
    /// square halo. Use [`crate::pieces::structures`] for exact intersections.
    ///
    /// # Errors
    ///
    /// Rejects invalid query coordinates, inconsistent worlds or failed layouts.
    pub fn nearby(
        &self,
        worker: &mut Worker<'_>,
        target: [i32; 2],
    ) -> Result<Vec<Generated>, Error> {
        self.validate(worker, target)?;
        let step = self.spread.spacing();
        let [xs, zs] = target.map(|v| (v - 8).div_euclid(step)..=(v + 8).div_euclid(step));
        let mut results = Vec::new();
        for x in xs {
            for z in zs.clone() {
                let owner = self.candidate([x * step, z * step])?;
                if valid(owner)
                    && owner[0].abs_diff(target[0]) <= 8
                    && owner[1].abs_diff(target[1]) <= 8
                    && let Some(start) = self.generate(worker, owner)?
                {
                    results.push(start);
                }
            }
        }
        Ok(results)
    }

    fn validate(&self, worker: &Worker<'_>, position: [i32; 2]) -> Result<(), Error> {
        if self.seed != worker.seed() {
            return Err(Error::Seed);
        }
        if !valid(position) {
            return Err(end::Error::Chunk(position).into());
        }
        Ok(())
    }
}

fn valid(position: [i32; 2]) -> bool {
    position
        .into_iter()
        .all(|v| (-1_874_999..=1_874_998).contains(&v))
}
