//! Eligibility for the six scattered structure sets at the chunk center.

use super::{Error, Terrain, grid};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    biomes::{BiomeId, Biomes},
    placement::{self, Grid},
    scattered::{self, Kind, Start},
    starts::{self, Choices},
};
use std::collections::{BTreeMap, BTreeSet};

const TREASURE: &str = "minecraft:buried_treasures";
pub(super) const SETS: [&str; 6] = [
    TREASURE,
    "minecraft:desert_pyramids",
    "minecraft:igloos",
    "minecraft:jungle_temples",
    "minecraft:shipwrecks",
    "minecraft:swamp_huts",
];

#[derive(Debug)]
pub(super) struct Scattered<'a> {
    seed: i64,
    biomes: &'a Biomes,
    sets: Vec<Set>,
    sizes: BTreeMap<String, [i32; 3]>,
}

#[derive(Debug)]
struct Set {
    treasure: bool,
    grid: Grid,
    choices: Choices<Variant>,
}

#[derive(Debug)]
struct Variant {
    kind: Kind,
    allowed: BTreeSet<BiomeId>,
}

impl Set {
    fn new(data: &DataPack, biomes: &Biomes, id: &str) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", id)?;
        let placement = &descriptor["placement"];
        let treasure = id == TREASURE;
        if treasure {
            if placement["frequency"] != 0.01
                || placement["frequency_reduction_method"] != "legacy_type_2"
                || placement["spacing"] != 1
                || placement["separation"] != 0
                || placement["salt"] != 0
                || placement.get("exclusion_zone").is_some()
            {
                return Err(Error::Field("treasure placement"));
            }
        } else if placement.as_object().is_none_or(|fields| fields.len() != 4) {
            return Err(Error::Field("scattered placement"));
        }
        let mut variants = Vec::new();
        for row in descriptor["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?
        {
            let key = row["structure"].as_str().ok_or(Error::Field("structure"))?;
            let kind = Kind::from_id(key).ok_or(Error::Field("scattered structure"))?;
            let rule = data.worldgen("structure", key)?;
            let ty = match kind {
                Kind::Jungle => "minecraft:jungle_temple",
                Kind::Beached => "minecraft:shipwreck",
                _ => kind.id(),
            };
            if rule["type"] != ty
                || rule.get("terrain_adaptation").is_some()
                || (matches!(kind, Kind::Ship | Kind::Beached)
                    && rule["is_beached"] != (kind == Kind::Beached))
            {
                return Err(Error::Field("scattered variant"));
            }
            let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
            let allowed = starts::biomes(data, tag)?
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biome")))
                .collect::<Result<_, _>>()?;
            let weight = row["weight"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or(Error::Field("weight"))?;
            variants.push((weight, Variant { kind, allowed }));
        }
        Ok(Self {
            treasure,
            grid: grid(data, id)?,
            choices: Choices::new(variants)?,
        })
    }

    fn accepts(&self, seed: i64, chunk: [i32; 2]) -> Result<bool, Error> {
        if self.treasure {
            // The verified treasure grid nominates every chunk.
            return Ok(placement::legacy_treasure(seed, chunk, 0.01));
        }
        Ok(self.grid.candidate(seed, chunk)? == chunk)
    }
}

impl<'a> Scattered<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let biomes = terrain.biomes();
        Ok(Self {
            seed: terrain.seed(),
            biomes,
            sets: SETS
                .into_iter()
                .map(|id| Set::new(data, biomes, id))
                .collect::<Result<_, _>>()?,
            sizes: scattered::sizes(data, terrain.blocks())?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Start>, Error> {
        let mut accepted = Vec::new();
        let [x, z] = chunk.map(|c| c * 16 + 8);
        for set in &self.sets {
            if !set.accepts(self.seed, chunk)? {
                continue;
            }
            let mut biome = self.biomes.noise_cursor();
            let start =
                set.choices
                    .try_select(self.seed, chunk, |variant| -> Result<_, Error> {
                        let allowed = |id| variant.allowed.contains(&id);
                        if !(-17..=79).any(|q| allowed(biome([x, q * 4, z]))) {
                            return Ok(None);
                        }
                        let dimensions = match variant.kind {
                            Kind::Desert => Some((21, 21)),
                            Kind::Jungle => Some((12, 15)),
                            _ => None,
                        };
                        if let Some((width, depth)) = dimensions
                            && !scattered::high_enough(chunk, width, depth, |at| {
                                starts::base_heights(self.seed, self.biomes, at).map(|h| h.surface)
                            })?
                        {
                            return Ok(None);
                        }
                        let column = starts::base_heights(self.seed, self.biomes, [x, z])?;
                        let y = match variant.kind {
                            Kind::Treasure | Kind::Ship => column.floor,
                            _ => column.surface,
                        };
                        if !allowed(biome([x, y.div_euclid(4) * 4, z])) {
                            return Ok(None);
                        }
                        Ok(Some(variant.kind.generate(
                            self.seed,
                            chunk,
                            &self.sizes,
                        )?))
                    })?;
            if let Some(start) = start {
                accepted.push(start);
            }
        }
        Ok(accepted)
    }
}
