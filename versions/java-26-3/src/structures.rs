//! Fresh starts, references and terrain adjustments for all 18 stock
//! normal Overworld structure sets. No blocks are placed at this stage.
//!
//! Supply the complete radius-eight owner neighborhood to [`Structures::linked`].
//! Mixed adaptations can use an observed traversal or a proof that all
//! supported traversals yield identical target densities.

mod jigsaws;
mod links;
mod mansions;
mod mineshaft;
mod monuments;
mod portals;
mod ruins;
mod scattered;
mod strongholds;
use ruins::OceanRuins;
pub use ruins::RuinError;

use crate::PROFILE;
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::{
    beardifier::{Inputs, InvalidBox},
    density::NoisePreset,
    jigsaw, mansions as mansion, mineshaft as mine, monument, ocean_ruin,
    placement::{self, Grid, Spread},
    portals as portal,
    random::InvalidBound,
    scattered as scatter, starts, stronghold,
    templates::Bounds,
    terrain::Terrain,
};
pub use links::{Linked, Traversal};
use mineshaft::Mineshafts;

/// Implemented structure sets in query order.
pub const SUPPORTED_SETS: [&str; 18] = [
    mine::SET,
    ocean_ruin::SET,
    jigsaws::SETS[0],
    jigsaws::SETS[1],
    jigsaws::SETS[2],
    jigsaws::SETS[3],
    jigsaws::SETS[4],
    jigsaws::SETS[5],
    strongholds::SET,
    monuments::SET,
    portal::SET,
    scattered::SETS[0],
    scattered::SETS[1],
    scattered::SETS[2],
    scattered::SETS[3],
    scattered::SETS[4],
    scattered::SETS[5],
    mansion::SET,
];

/// Failed to resolve or link 26.3 structure families.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Cache, release, terrain preset or block registry does not match.
    #[error("expected matching normal Java 26.3 terrain and cache")]
    Profile,
    /// Required registry data was missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A required stock setting is missing or unsupported.
    #[error("invalid 26.3 structure field {0}")]
    Field(&'static str),
    /// The jigsaw layout failed.
    #[error(transparent)]
    Jigsaw(#[from] jigsaw::Error),
    /// The stronghold rings or layout could not be generated.
    #[error(transparent)]
    Stronghold(#[from] stronghold::Error),
    /// A ruined portal setup, climate or geometry query failed.
    #[error(transparent)]
    Portal(#[from] portal::Error),
    /// The scattered structure layout could not be generated.
    #[error(transparent)]
    Scattered(#[from] scatter::Error),
    /// The woodland mansion layout could not be generated.
    #[error(transparent)]
    Mansion(#[from] mansion::Error),
    /// A base column could not be sampled.
    #[error(transparent)]
    Height(#[from] crabgen_worldgen::aquifer::Error),
    /// A placement grid or exclusion could not be evaluated.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// A biome selector or set was malformed.
    #[error(transparent)]
    Definition(#[from] starts::Error),
    /// A random draw was invalid.
    #[error(transparent)]
    Draw(#[from] InvalidBound),
    /// Multiple influencing IDs require an observed manager order.
    #[error("ambiguous terrain structure order at {0:?}")]
    AmbiguousOrder([i32; 2]),
    /// Observed order omits, repeats or invents a terrain structure ID.
    #[error("invalid terrain structure order at {0:?}")]
    InvalidOrder([i32; 2]),
    /// The mineshaft candidate could not be generated.
    #[error(transparent)]
    Mine(#[from] mine::Error),
    /// The ocean ruin candidate could not be generated.
    #[error(transparent)]
    Ruin(#[from] RuinError),
    /// A requested owner or target is outside the Overworld.
    #[error("structure chunk outside the Overworld at {0:?}")]
    Chunk([i32; 2]),
    /// An owner was supplied twice or belongs to another seed.
    #[error("inconsistent owner {0} at {1:?}")]
    Owner(String, [i32; 2]),
    /// A density input had invalid bounds.
    #[error(transparent)]
    Bounds(#[from] InvalidBox),
}

/// Preloaded rules and template connectors for one normal Overworld seed.
/// This owns its resources, sharing the immutable biome graph with the
/// terrain generator. A single instance may serve concurrent workers.
#[derive(Debug)]
pub struct Structures {
    seed: i64,
    mines: Mineshafts,
    ruins: OceanRuins,
    jigsaws: jigsaws::Jigsaws,
    strongholds: strongholds::Strongholds,
    monuments: monuments::Monuments,
    portals: portals::Portals,
    scattered: scattered::Scattered,
    mansions: mansions::Mansions,
}

impl Structures {
    /// Bind supported families to one verified terrain source.
    ///
    /// # Errors
    /// Returns an error on incompatible caches, non-normal noise presets
    /// or unsupported resources.
    pub fn new(data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        if data.version() != PROFILE.release
            || data.data_version() != PROFILE.data_version
            || terrain.biomes().router().preset() != NoisePreset::Normal
            || !terrain.blocks().is_for(data)
        {
            return Err(Error::Profile);
        }
        Ok(Self {
            seed: terrain.seed(),
            mines: Mineshafts::new(data, terrain)?,
            ruins: OceanRuins::new(data, terrain)?,
            jigsaws: jigsaws::Jigsaws::new(data, terrain)?,
            strongholds: strongholds::Strongholds::new(data, terrain)?,
            monuments: monuments::Monuments::new(data, terrain)?,
            portals: portals::Portals::new(data, terrain)?,
            scattered: scattered::Scattered::new(data, terrain)?,
            mansions: mansions::Mansions::new(data, terrain)?,
        })
    }

    /// Generate the accepted starts owned by an absolute X/Z chunk.
    /// The result covers every set in [`SUPPORTED_SETS`].
    ///
    /// # Errors
    /// Rejects invalid coordinates, draws, template projections and columns.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Start>, Error> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        let owner = |family| Start {
            seed: self.seed,
            chunk,
            family,
        };
        let mut found = Vec::new();
        if let Some(start) = self.mines.in_chunk(chunk)? {
            found.push(owner(Family::Mine(start)));
        }
        if let Some(start) = self.ruins.in_chunk(chunk)? {
            found.push(owner(Family::Ruin(start)));
        }
        for start in self.jigsaws.in_chunk(chunk)? {
            found.push(owner(Family::Jigsaw(start)));
        }
        if let Some(start) = self.strongholds.in_chunk(chunk)? {
            found.push(owner(Family::Stronghold(start)));
        }
        if let Some(start) = self.monuments.in_chunk(chunk)? {
            found.push(owner(Family::Monument(start)));
        }
        if let Some(start) = self.portals.in_chunk(chunk)? {
            found.push(owner(Family::Portal(start)));
        }
        for start in self.scattered.in_chunk(chunk)? {
            found.push(owner(Family::Scattered(start)));
        }
        if let Some(start) = self.mansions.in_chunk(chunk)? {
            found.push(owner(Family::Mansion(start)));
        }
        Ok(found)
    }
}

#[derive(Debug)]
enum Family {
    Mine(mine::Start),
    Ruin(ocean_ruin::Start),
    Jigsaw(jigsaws::Start),
    Stronghold(stronghold::Generated),
    Monument(monument::Building),
    Portal(portal::Start),
    Scattered(scatter::Start),
    Mansion(mansion::Start),
}

/// Unplaced accepted structure, retaining typed layout in memory.
#[derive(Debug)]
pub struct Start {
    seed: i64,
    chunk: [i32; 2],
    family: Family,
}

impl Start {
    /// Namespaced structure ID used as the saved map key.
    #[must_use]
    pub fn id(&self) -> &str {
        match &self.family {
            Family::Mine(start) => start.id(),
            Family::Ruin(start) => start.id(),
            Family::Jigsaw(start) => &start.id,
            Family::Stronghold(_) => strongholds::ID,
            Family::Monument(_) => monuments::ID,
            Family::Portal(start) => start.id(),
            Family::Scattered(start) => start.id(),
            Family::Mansion(_) => mansion::ID,
        }
    }

    /// Absolute owner coordinates in X/Z chunks.
    #[must_use]
    pub fn chunk(&self) -> [i32; 2] {
        self.chunk
    }

    /// Inclusive X/Y/Z bounds for reference creation.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        match &self.family {
            Family::Mine(start) => start.bounds(),
            Family::Ruin(start) => start.bounds(),
            Family::Jigsaw(start) => start.layout.bounds(),
            Family::Stronghold(start) => start.bounds(),
            Family::Monument(start) => start.bounds(),
            Family::Portal(start) => start.bounds(),
            Family::Scattered(start) => start.bounds(),
            Family::Mansion(start) => start.bounds(),
        }
    }

    fn adjusts_terrain(&self) -> bool {
        match &self.family {
            Family::Stronghold(_) => true,
            Family::Jigsaw(start) => {
                start.adjustment != crabgen_worldgen::beardifier::Adjustment::None
            }
            Family::Mine(_)
            | Family::Ruin(_)
            | Family::Monument(_)
            | Family::Portal(_)
            | Family::Scattered(_)
            | Family::Mansion(_) => false,
        }
    }

    /// Append one linked start's density inputs in child order.
    /// Call in structure-manager order when aggregating multiple families.
    ///
    /// # Errors
    /// Rejects inverted child bounds.
    pub fn contribute(&self, inputs: &mut Inputs) -> Result<(), InvalidBox> {
        match &self.family {
            Family::Mine(_)
            | Family::Ruin(_)
            | Family::Monument(_)
            | Family::Portal(_)
            | Family::Scattered(_)
            | Family::Mansion(_) => Ok(()),
            Family::Jigsaw(start) => start.layout.contribute(inputs, start.adjustment),
            Family::Stronghold(start) => start.contribute(inputs),
        }
    }

    /// Materialize the stock pre-placement owner tag, including the 26.3 ID.
    #[must_use]
    pub fn tag(&self) -> Compound {
        let children = match &self.family {
            Family::Jigsaw(start) => start.layout.children(),
            Family::Mine(start) => start.children(),
            Family::Ruin(start) => start.children(),
            Family::Stronghold(start) => start.children(),
            Family::Monument(start) => vec![start.child()],
            Family::Portal(start) => vec![start.child()],
            Family::Scattered(start) => start.children().to_vec(),
            Family::Mansion(start) => start.children().to_vec(),
        };
        let children = children.into_iter().map(Tag::Compound).collect();
        Compound::from([
            ("id".into(), Tag::String(self.id().into())),
            ("ChunkX".into(), Tag::Int(self.chunk[0])),
            ("ChunkZ".into(), Tag::Int(self.chunk[1])),
            ("references".into(), Tag::Int(0)),
            ("Children".into(), Tag::List(TagType::Compound, children)),
        ])
    }
}

fn grid(data: &DataPack, id: &str) -> Result<Grid, Error> {
    let descriptor = data.worldgen("structure_set", id)?;
    let placement = &descriptor["placement"];
    if placement["type"] != "minecraft:random_spread" {
        return Err(Error::Field("placement"));
    }
    let number = |key: &'static str| {
        placement[key]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Error::Field(key))
    };
    let spread = match placement.get("spread_type").and_then(|v| v.as_str()) {
        None | Some("linear") => Spread::Linear,
        Some("triangular") => Spread::Triangular,
        _ => return Err(Error::Field("spread_type")),
    };
    Ok(Grid::new(
        number("spacing")?,
        number("separation")?,
        number("salt")?,
        spread,
    )?)
}
