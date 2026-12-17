//! Fresh starts in selected normal Overworld structure families.
//!
//! [`SUPPORTED_SETS`] is only part of the 26.3 registry. The caller must
//! also generate the other applicable families before marking a chunk as
//! having completed the structure stages. This module places no blocks.

mod mineshaft;
mod ruins;
use ruins::OceanRuins;
pub use ruins::RuinError;

use crate::{PROFILE, trial};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::{
    beardifier::{Inputs, InvalidBox},
    mineshaft as mine, ocean_ruin, placement,
    templates::Bounds,
    terrain::Terrain,
};
use mineshaft::Mineshafts;
use std::collections::{BTreeMap, BTreeSet};

/// Implemented structure sets in query order.
pub const SUPPORTED_SETS: [&str; 3] = [mine::SET, ocean_ruin::SET, trial::ID];

/// Failed to resolve or link the selected 26.3 structure families.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Cache, release or block registry identities are inconsistent.
    #[error("expected matching normal Java 26.3 terrain and cache")]
    Profile,
    /// Required registry data was missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A required stock setting is missing or unsupported.
    #[error("invalid 26.3 structure field {0}")]
    Field(&'static str),
    /// The trial chamber candidate could not be generated.
    #[error(transparent)]
    Trial(#[from] trial::Error),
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
    Owner(&'static str, [i32; 2]),
    /// A density input had invalid bounds.
    #[error(transparent)]
    Bounds(#[from] InvalidBox),
}

/// Preloaded rules and template connectors for one normal Overworld seed.
#[derive(Debug)]
pub struct Structures<'a> {
    seed: i64,
    mines: Mineshafts<'a>,
    ruins: OceanRuins<'a>,
    trials: trial::TrialChambers<'a>,
}

impl<'a> Structures<'a> {
    /// Bind supported families to one verified terrain source.
    ///
    /// # Errors
    /// Returns an error on incompatible caches or unsupported resources.
    pub fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        if data.version() != PROFILE.release
            || data.data_version() != PROFILE.data_version
            || !terrain.blocks().is_for(data)
        {
            return Err(Error::Profile);
        }
        Ok(Self {
            seed: terrain.seed(),
            mines: Mineshafts::new(data, terrain)?,
            ruins: OceanRuins::new(data, terrain)?,
            trials: trial::TrialChambers::new(data, terrain)?,
        })
    }

    /// Generate the accepted starts owned by an absolute X/Z chunk.
    /// Empty results describe only [`SUPPORTED_SETS`].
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
        if let Some(start) = self.trials.in_chunk(chunk)? {
            found.push(owner(Family::Trial(start)));
        }
        Ok(found)
    }

    /// Link a target from all accepted owners in its radius-eight neighborhood.
    /// The input may contain more distant starts. References are ordered within
    /// each structure type. Only trial chambers affect terrain in this subset.
    ///
    /// # Errors
    /// Rejects out-of-world targets, duplicate owners, mixed seeds and
    /// invalid child bounds.
    pub fn linked(&self, target: [i32; 2], owners: &[Start]) -> Result<Linked, Error> {
        let mut inputs = Inputs::new(target).map_err(|_| Error::Chunk(target))?;
        let mut grouped = BTreeMap::<_, Vec<_>>::new();
        let mut seen = BTreeSet::new();
        for start in owners {
            if start.seed != self.seed || !seen.insert((start.id(), start.chunk)) {
                return Err(Error::Owner(start.id(), start.chunk));
            }
            let bounds = start.bounds();
            if placement::intersects(target, bounds.min, bounds.max) {
                grouped.entry(start.id()).or_default().push(start.chunk);
            }
        }
        let mut references = BTreeMap::new();
        for (id, positions) in grouped {
            let links = placement::references(target, positions);
            if links.is_empty() {
                continue;
            }
            if id == trial::ID {
                for &link in &links {
                    let start = owners
                        .iter()
                        .find(|s| s.id() == id && placement::pack(s.chunk) == link)
                        .ok_or(Error::Owner(id, target))?;
                    start.contribute(&mut inputs)?;
                }
            }
            references.insert(id, links);
        }
        Ok(Linked { references, inputs })
    }
}

#[derive(Debug)]
enum Family {
    Mine(mine::Start),
    Ruin(ocean_ruin::Start),
    Trial(trial::Start),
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
    pub fn id(&self) -> &'static str {
        match &self.family {
            Family::Mine(start) => start.id(),
            Family::Ruin(start) => start.id(),
            Family::Trial(_) => trial::ID,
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
            Family::Trial(start) => start.bounds(),
        }
    }

    /// Append one linked start's density inputs in child order.
    /// Call in structure-manager order when aggregating multiple families.
    ///
    /// # Errors
    /// Rejects inverted child bounds.
    pub fn contribute(&self, inputs: &mut Inputs) -> Result<(), InvalidBox> {
        match &self.family {
            Family::Mine(_) | Family::Ruin(_) => Ok(()),
            Family::Trial(start) => start.contribute(inputs),
        }
    }

    /// Materialize the stock pre-placement owner tag, including the 26.3 ID.
    #[must_use]
    pub fn tag(&self) -> Compound {
        let children = match &self.family {
            Family::Trial(start) => return start.tag(),
            Family::Mine(start) => start.children(),
            Family::Ruin(start) => start.children(),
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

/// Family-specific reference arrays and selected density contributions.
#[derive(Debug)]
pub struct Linked {
    /// Nonempty serialized reference arrays by namespaced structure ID.
    pub references: BTreeMap<&'static str, Vec<i64>>,
    /// Typed inputs for the families in [`SUPPORTED_SETS`].
    pub inputs: Inputs,
}
