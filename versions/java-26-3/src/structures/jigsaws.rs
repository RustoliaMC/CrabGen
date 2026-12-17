//! The six stock Overworld jigsaw sets share one catalog of connectors.

use super::{Error, Terrain, grid};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    beardifier::Adjustment,
    biomes::{BiomeId, Biomes},
    jigsaw::{self, Catalog, Layout, Pools, Rule},
    placement::{self, Grid},
    starts::{self, Choices},
};
use std::collections::BTreeSet;

const VILLAGES: &str = "minecraft:villages";
const OUTPOSTS: &str = "minecraft:pillager_outposts";

pub(super) const SETS: [&str; 6] = [
    "minecraft:abandoned_camp",
    "minecraft:ancient_cities",
    OUTPOSTS,
    "minecraft:trail_ruins",
    "minecraft:trial_chambers",
    VILLAGES,
];

#[derive(Debug)]
pub(super) struct Jigsaws<'a> {
    seed: i64,
    catalog: Catalog,
    biomes: &'a Biomes,
    sets: Vec<Set>,
}

#[derive(Debug)]
struct Set {
    grid: Grid,
    exclude_villages: Option<Grid>,
    choices: Choices<Entry>,
}

#[derive(Debug)]
struct Entry {
    rule: Rule,
    allowed: BTreeSet<BiomeId>,
}

#[derive(Debug)]
pub(super) struct Start {
    pub(super) id: String,
    pub(super) layout: Layout,
    pub(super) adjustment: Adjustment,
}

impl Set {
    fn new(data: &DataPack, biomes: &Biomes, id: &str) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", id)?;
        let placement = &descriptor["placement"];
        let exclude_villages = if id == OUTPOSTS {
            let zone = &placement["exclusion_zone"];
            if placement["frequency_reduction_method"] != "legacy_type_1"
                || placement["frequency"] != 0.2
                || zone["other_set"] != VILLAGES
                || zone["chunk_count"] != 10
            {
                return Err(Error::Field("outpost exclusion"));
            }
            Some(grid(data, VILLAGES)?)
        } else {
            if placement.get("frequency").is_some() || placement.get("exclusion_zone").is_some() {
                return Err(Error::Field("jigsaw placement"));
            }
            None
        };
        let mut entries = Vec::new();
        for row in descriptor["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?
        {
            let weight = row["weight"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(Error::Field("weight"))?;
            let key = row["structure"].as_str().ok_or(Error::Field("structure"))?;
            let rule = Rule::load(data, key)?;
            let allowed = starts::biomes(data, rule.biomes())?
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
            entries.push((weight, Entry { rule, allowed }));
        }
        Ok(Self {
            grid: grid(data, id)?,
            exclude_villages,
            choices: Choices::new(entries)?,
        })
    }

    fn accepts(&self, seed: i64, chunk: [i32; 2]) -> Result<bool, Error> {
        if self.grid.candidate(seed, chunk)? != chunk {
            return Ok(false);
        }
        let Some(villages) = self.exclude_villages else {
            return Ok(true);
        };
        // Vanilla takes the reciprocal of the pinned 0.2f frequency.
        Ok(placement::legacy_outpost(seed, chunk, 5)?
            && villages.clear_of_candidates(seed, chunk, 10)?)
    }
}

impl<'a> Jigsaws<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let biomes = terrain.biomes();
        let sets = SETS
            .iter()
            .map(|id| Set::new(data, biomes, id))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            seed: terrain.seed(),
            biomes,
            sets,
            catalog: Catalog::load(data, terrain.blocks(), Pools::Overworld)?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Start>, Error> {
        let mut accepted = Vec::new();
        for set in &self.sets {
            if !set.accepts(self.seed, chunk)? {
                continue;
            }
            let mut cursor = self.biomes.noise_cursor();
            let start = set
                .choices
                .try_select(self.seed, chunk, |entry| -> Result<_, Error> {
                    let layout = self.catalog.generate(
                        self.seed,
                        &entry.rule,
                        chunk,
                        |at| entry.allowed.contains(&cursor(at)),
                        |at| {
                            starts::base_heights(self.seed, self.biomes, at)
                                .map(|h| h.surface + 1)
                                .map_err(|e| jigsaw::Error::Surface(Box::new(e)))
                        },
                    )?;
                    Ok(layout.map(|layout| Start {
                        id: entry.rule.name().to_owned(),
                        layout,
                        adjustment: entry.rule.adjustment(),
                    }))
                })?;
            if let Some(start) = start {
                accepted.push(start);
            }
        }
        Ok(accepted)
    }
}
