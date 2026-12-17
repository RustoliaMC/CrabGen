//! Ocean ruin candidates and ocean-floor biome eligibility.

use super::Terrain;
use crabgen_data::DataPack;
use crabgen_worldgen::{
    aquifer,
    biomes::{BiomeId, Biomes},
    ocean_ruin::{self, Ruin, Start},
    placement::{self, Grid, Spread},
    random::{InvalidBound, LegacyRandom, WorldgenRandom},
    starts::{self, Choices},
    templates::{self, Template},
};
use std::collections::{BTreeMap, BTreeSet};

/// Loading or testing an ocean ruin candidate failed.
#[derive(Debug, thiserror::Error)]
pub enum RuinError {
    /// A required resource could not be loaded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The structure descriptor was incomplete or unsupported.
    #[error("invalid ocean ruin field {0}")]
    Field(&'static str),
    /// Grid selection failed.
    #[error(transparent)]
    Grid(#[from] placement::Error),
    /// A biome tag or weighted list could not be resolved.
    #[error(transparent)]
    Definition(#[from] starts::Error),
    /// The ocean floor could not be sampled.
    #[error(transparent)]
    Height(#[from] aquifer::Error),
    /// A reserved template was invalid.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A random draw bound was invalid.
    #[error(transparent)]
    Draw(#[from] InvalidBound),
    /// The layout or template settings could not be resolved.
    #[error(transparent)]
    Layout(#[from] ocean_ruin::Error),
}

#[derive(Debug)]
pub(super) struct OceanRuins<'a> {
    seed: i64,
    biomes: &'a Biomes,
    choices: Choices<Variant>,
    sizes: BTreeMap<String, [i32; 3]>,
    grid: Grid,
}

#[derive(Debug)]
struct Variant {
    layout: Ruin,
    allowed: BTreeSet<BiomeId>,
}

impl<'a> OceanRuins<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, RuinError> {
        let descriptor = data.worldgen("structure_set", ocean_ruin::SET)?;
        let placement = &descriptor["placement"];
        if placement["type"] != "minecraft:random_spread"
            || placement.as_object().is_none_or(|o| o.len() != 4)
        {
            return Err(RuinError::Field("placement"));
        }
        let number = |key: &'static str| {
            placement[key]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(RuinError::Field(key))
        };
        let grid = Grid::new(
            number("spacing")?,
            number("separation")?,
            number("salt")?,
            Spread::Linear,
        )?;
        let biomes = terrain.biomes();
        let mut choices = Vec::new();
        for row in descriptor["structures"]
            .as_array()
            .ok_or(RuinError::Field("structures"))?
        {
            let id = row["structure"]
                .as_str()
                .ok_or(RuinError::Field("structure"))?;
            let weight = row["weight"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(RuinError::Field("weight"))?;
            let info = data.worldgen("structure", id)?;
            let layout = Ruin::parse(
                &info,
                id.strip_prefix("minecraft:ocean_ruin_")
                    .ok_or(RuinError::Field("structure"))?,
            )?;
            let tag = info["biomes"].as_str().ok_or(RuinError::Field("biomes"))?;
            let allowed = starts::biomes(data, tag)?
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(RuinError::Field("biomes")))
                .collect::<Result<_, _>>()?;
            choices.push((weight, Variant { layout, allowed }));
        }
        let mut sizes = BTreeMap::new();
        for path in data.paths() {
            if let Some(id) = path
                .strip_prefix("data/minecraft/structure/")
                .and_then(|path| path.strip_suffix(".nbt"))
                .filter(|id| id.starts_with("underwater_ruin/"))
            {
                sizes.insert(
                    id.to_owned(),
                    Template::load(data, terrain.blocks(), id)?.size(),
                );
            }
        }
        Ok(Self {
            seed: terrain.seed(),
            biomes,
            choices: Choices::new(choices)?,
            sizes,
            grid,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Start>, RuinError> {
        if self.grid.candidate(self.seed, chunk)? != chunk {
            return Ok(None);
        }
        let [x, z] = chunk.map(|n| n * 16 + 8);
        let mut biome = self.biomes.noise_cursor();
        self.choices.try_select(self.seed, chunk, |variant| {
            // Keep this cursor through the vertical precheck and any retries.
            if !(-17..=79).any(|q| variant.allowed.contains(&biome([x, 4 * q, z]))) {
                return Ok(None);
            }
            let y = starts::base_heights(self.seed, self.biomes, [x, z])?.floor;
            if !variant
                .allowed
                .contains(&biome([x, y.div_euclid(4) * 4, z]))
            {
                return Ok(None);
            }
            let mut random = WorldgenRandom::new(LegacyRandom::new(0));
            random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
            let layout = variant
                .layout
                .generate(&mut random, chunk, |id| self.sizes.get(id).copied())?;
            Ok(Some(layout))
        })
    }
}
