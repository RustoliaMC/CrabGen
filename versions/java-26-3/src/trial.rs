//! Trial chamber starts and terrain inputs for the normal Java 26.3 Overworld.
//!
//! Generate one `Start` per accepted owner with [`TrialChambers::in_chunk`].
//! Supply all such starts from the target's eight-chunk neighborhood to
//! [`TrialChambers::linked`]. These are one family's contributions to the
//! structure stages. Other Overworld families and block placement are separate.

use crate::PROFILE;
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::{
    beardifier::{Adjustment, Inputs, InvalidBox},
    biomes::{BiomeId, Biomes},
    jigsaw::{self, Catalog, Layout, Pools, Rule},
    placement::{self, Grid, Spread},
    templates::Bounds,
    terrain::Terrain,
};
use std::collections::BTreeSet;

/// Structure ID and single-member structure set.
pub const ID: &str = "minecraft:trial_chambers";

/// Failure to prepare or generate a trial chamber.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The data or block registry belongs to a different release.
    #[error("expected matching normal Java 26.3 terrain and cache")]
    Profile,
    /// A 26.3 registry file could not be loaded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A stock structure or biome field was absent or unsupported.
    #[error("invalid trial chamber setting {0}")]
    Field(&'static str),
    /// Grid settings or coordinates were invalid.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Pool loading or layout failed.
    #[error(transparent)]
    Layout(#[from] jigsaw::Error),
    /// A generated piece had inverted bounds.
    #[error(transparent)]
    Bounds(#[from] InvalidBox),
    /// The query lies outside the world.
    #[error("invalid trial chamber chunk {0:?}")]
    Chunk([i32; 2]),
    /// The supplied owners do not belong to this world.
    #[error("inconsistent trial chamber owner at {0:?}")]
    Owner([i32; 2]),
}

/// Immutable settings and template connectors for one normal Overworld.
#[derive(Debug)]
pub struct TrialChambers<'a> {
    seed: i64,
    biomes: &'a Biomes,
    allowed: BTreeSet<BiomeId>,
    grid: Grid,
    rule: Rule,
    catalog: Catalog,
}

impl<'a> TrialChambers<'a> {
    /// Bind the 26.3 biome tag and trial-specific pools to the verified terrain.
    ///
    /// # Errors
    /// Rejects incompatible packs, missing biome IDs and invalid settings.
    pub fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        if data.version() != PROFILE.release
            || data.data_version() != PROFILE.data_version
            || !terrain.blocks().is_for(data)
        {
            return Err(Error::Profile);
        }
        let rule = Rule::load(data, ID)?;
        let biomes = terrain.biomes();
        let allowed = allowed_biomes(data, biomes, rule.biomes())?;
        Ok(Self {
            seed: terrain.seed(),
            biomes,
            allowed,
            grid: grid(data)?,
            rule,
            catalog: Catalog::load(data, terrain.blocks(), Pools::TrialChambers)?,
        })
    }

    /// Generate an accepted start at an absolute owner chunk, if any.
    /// The set has one member, so it consumes no weighted selection draw.
    ///
    /// # Errors
    /// Rejects out-of-range chunks or invalid layout inputs.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        if self.grid.candidate(self.seed, chunk)? != chunk {
            return Ok(None);
        }
        let mut cursor = self.biomes.noise_cursor();
        let layout = self.catalog.generate(
            self.seed,
            &self.rule,
            chunk,
            |at| self.allowed.contains(&cursor(at)),
            |_| Err(jigsaw::Error::Field("trial chamber surface projection")),
        )?;
        Ok(layout.map(|layout| Start {
            chunk,
            layout,
            seed: self.seed,
        }))
    }

    /// Resolve trial references from a complete radius-eight start halo.
    /// Extra owners and repeated coordinates are permitted. Preserve the
    /// order of the packed reference set when accumulating density inputs.
    ///
    /// # Errors
    /// Rejects out-of-world targets, mixed seeds or invalid piece bounds.
    pub fn linked(&self, target: [i32; 2], owners: &[Start]) -> Result<Linked, Error> {
        let mut inputs = Inputs::new(target).map_err(|_| Error::Chunk(target))?;
        if let Some(start) = owners.iter().find(|s| s.seed != self.seed) {
            return Err(Error::Owner(start.chunk));
        }
        let touching = owners.iter().filter_map(|start| {
            let bounds = start.bounds();
            placement::intersects(target, bounds.min, bounds.max).then_some(start.chunk)
        });
        let references = placement::references(target, touching);
        for &link in &references {
            let start = owners
                .iter()
                .find(|s| placement::pack(s.chunk) == link)
                .ok_or(Error::Owner(target))?;
            start.contribute(&mut inputs)?;
        }
        Ok(Linked { references, inputs })
    }
}

/// An accepted owner. Geometry stays typed until the caller requests NBT.
#[derive(Debug)]
pub struct Start {
    seed: i64,
    chunk: [i32; 2],
    layout: Layout,
}

impl Start {
    /// Absolute X and Z chunk coordinates of the owner.
    #[must_use]
    pub fn chunk(&self) -> [i32; 2] {
        self.chunk
    }

    /// Inclusive world-space bounds with 12 blocks of terrain inflation.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.layout.bounds()
    }

    /// Add this linked start's typed rigid pieces and junctions in stock order.
    ///
    /// # Errors
    /// Returns an error for inverted piece bounds.
    pub fn contribute(&self, inputs: &mut Inputs) -> Result<(), InvalidBox> {
        self.layout.contribute(inputs, Adjustment::Encapsulate)
    }

    /// Materialize the 26.3 pre-placement start including its structure ID.
    #[must_use]
    pub fn tag(&self) -> Compound {
        let children = self
            .layout
            .children()
            .into_iter()
            .map(Tag::Compound)
            .collect();
        Compound::from([
            ("id".into(), Tag::String(ID.into())),
            ("ChunkX".into(), Tag::Int(self.chunk[0])),
            ("ChunkZ".into(), Tag::Int(self.chunk[1])),
            ("references".into(), Tag::Int(0)),
            ("Children".into(), Tag::List(TagType::Compound, children)),
        ])
    }
}

/// Only the trial chamber references and inputs for one target chunk.
#[derive(Debug)]
pub struct Linked {
    /// Packed X/Z owner coordinates in stock reference iteration order.
    pub references: Vec<i64>,
    /// Clipped density inputs for this family in the same order.
    pub inputs: Inputs,
}

fn grid(data: &DataPack) -> Result<Grid, Error> {
    let entry = data.worldgen("structure_set", ID)?;
    let Some([single]) = entry["structures"].as_array().map(Vec::as_slice) else {
        return Err(Error::Field("structures"));
    };
    let placement = &entry["placement"];
    if single["structure"] != ID
        || single["weight"] != 1
        || placement["type"] != "minecraft:random_spread"
        || placement.as_object().is_none_or(|object| object.len() != 4)
    {
        return Err(Error::Field("structure_set"));
    }
    let number = |field: &'static str| {
        placement[field]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Error::Field(field))
    };
    Ok(Grid::new(
        number("spacing")?,
        number("separation")?,
        number("salt")?,
        Spread::Linear,
    )?)
}

fn allowed_biomes(
    data: &DataPack,
    biomes: &Biomes,
    selector: &str,
) -> Result<BTreeSet<BiomeId>, Error> {
    if selector != "#minecraft:has_structure/trial_chambers" {
        return Err(Error::Field("biomes"));
    }
    let tag = data.json("data/minecraft/tags/worldgen/biome/has_structure/trial_chambers.json")?;
    let values = tag["values"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or(Error::Field("values"))?;
    values
        .iter()
        .map(|v| {
            v.as_str()
                .and_then(|id| biomes.id(id))
                .ok_or(Error::Field("biome"))
        })
        .collect()
}
