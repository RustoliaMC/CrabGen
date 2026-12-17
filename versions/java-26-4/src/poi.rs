//! Fresh point-of-interest records for normal Java Edition 26.4 chunks.
//!
//! Derive POIs once from the finished block volume. Rebuilding a previously
//! played world this way would discard its claimed tickets.

mod section;
#[cfg(test)]
mod tests;

use crate::heightmaps::{self, VOLUME};
use crabgen_data::{
    DATA_VERSION, DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Document, Tag};
use section::Section;
use std::collections::BTreeSet;

/// Failure to resolve the stock point types or validate a chunk.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The pinned registry report is missing or malformed.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Required block tags could not be loaded.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// The set of registered types differs from the supported profile.
    #[error("unexpected 26.4 point of interest registry")]
    Registry,
    /// A state did not exist in the supplied registry.
    #[error("unknown POI block state {0:?}")]
    State(StateId),
    /// Chunk coordinates are outside the world bounds.
    #[error("invalid POI chunk {0:?}")]
    Chunk([i32; 2]),
    /// A complete block volume is required.
    #[error("expected {VOLUME} final block states, received {0}")]
    Volume(usize),
    /// A full sixteen-section Nether or End volume is required.
    #[error("expected 65536 final block states, received {0}")]
    Volume256(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Armorer,
    Butcher,
    Cartographer,
    Cleric,
    Farmer,
    Fisherman,
    Fletcher,
    Leatherworker,
    Librarian,
    Mason,
    Shepherd,
    Toolsmith,
    Weaponsmith,
    Home,
    Meeting,
    Beehive,
    BeeNest,
    NetherPortal,
    Lodestone,
    LightningRod,
    TestInstance,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Armorer => "minecraft:armorer",
            Self::Butcher => "minecraft:butcher",
            Self::Cartographer => "minecraft:cartographer",
            Self::Cleric => "minecraft:cleric",
            Self::Farmer => "minecraft:farmer",
            Self::Fisherman => "minecraft:fisherman",
            Self::Fletcher => "minecraft:fletcher",
            Self::Leatherworker => "minecraft:leatherworker",
            Self::Librarian => "minecraft:librarian",
            Self::Mason => "minecraft:mason",
            Self::Shepherd => "minecraft:shepherd",
            Self::Toolsmith => "minecraft:toolsmith",
            Self::Weaponsmith => "minecraft:weaponsmith",
            Self::Home => "minecraft:home",
            Self::Meeting => "minecraft:meeting",
            Self::Beehive => "minecraft:beehive",
            Self::BeeNest => "minecraft:bee_nest",
            Self::NetherPortal => "minecraft:nether_portal",
            Self::Lodestone => "minecraft:lodestone",
            Self::LightningRod => "minecraft:lightning_rod",
            Self::TestInstance => "minecraft:test_instance",
        }
    }

    fn tickets(self) -> i32 {
        match self {
            Self::Meeting => 32,
            Self::Beehive
            | Self::BeeNest
            | Self::NetherPortal
            | Self::Lodestone
            | Self::LightningRod
            | Self::TestInstance => 0,
            _ => 1,
        }
    }
}

/// Immutable mapping for all block states in one verified registry.
#[derive(Debug)]
pub struct Rules {
    states: Box<[Option<Kind>]>,
}

impl Rules {
    /// Bind the vanilla POI registrations to the local block and registry reports.
    ///
    /// # Errors
    ///
    /// Rejects missing state or tag data and unexpected POI registrations.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let beds = heightmaps::tag(data, blocks, "beds")?;
        let cauldrons = heightmaps::tag(data, blocks, "cauldrons")?;
        let rods = heightmaps::tag(data, blocks, "lightning_rods")?;
        let mut states = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::State(id))?;
            let kind = match state.name() {
                "minecraft:blast_furnace" => Some(Kind::Armorer),
                "minecraft:smoker" => Some(Kind::Butcher),
                "minecraft:cartography_table" => Some(Kind::Cartographer),
                "minecraft:brewing_stand" => Some(Kind::Cleric),
                "minecraft:composter" => Some(Kind::Farmer),
                "minecraft:barrel" => Some(Kind::Fisherman),
                "minecraft:fletching_table" => Some(Kind::Fletcher),
                "minecraft:lectern" => Some(Kind::Librarian),
                "minecraft:stonecutter" => Some(Kind::Mason),
                "minecraft:loom" => Some(Kind::Shepherd),
                "minecraft:smithing_table" => Some(Kind::Toolsmith),
                "minecraft:grindstone" => Some(Kind::Weaponsmith),
                "minecraft:bell" => Some(Kind::Meeting),
                "minecraft:beehive" => Some(Kind::Beehive),
                "minecraft:bee_nest" => Some(Kind::BeeNest),
                "minecraft:nether_portal" => Some(Kind::NetherPortal),
                "minecraft:lodestone" => Some(Kind::Lodestone),
                "minecraft:test_instance_block" => Some(Kind::TestInstance),
                key if beds.contains(key) && state.properties().any(|p| p == ("part", "head")) => {
                    Some(Kind::Home)
                }
                key if cauldrons.contains(key) => Some(Kind::Leatherworker),
                key if rods.contains(key) => Some(Kind::LightningRod),
                _ => None,
            };
            states.push(kind);
        }
        let registry = data.json("reports/registries.json")?;
        let entries = registry["minecraft:point_of_interest_type"]["entries"]
            .as_object()
            .ok_or(Error::Registry)?;
        let names = states
            .iter()
            .flatten()
            .map(|kind| kind.name())
            .collect::<BTreeSet<_>>();
        if names.len() != 21
            || names.len() != entries.len()
            || names.iter().any(|name| !entries.contains_key(*name))
        {
            return Err(Error::Registry);
        }
        Ok(Self {
            states: states.into_boxed_slice(),
        })
    }

    /// Return the fresh `poi` store record or `None` for an absent slot.
    ///
    /// The position is absolute chunk X, Z. Supply all 98,304 block states
    /// in X-fastest, then Z, then Y order starting at Y = −64. All tickets
    /// are initially unclaimed. This API must only be used on fresh chunks.
    ///
    /// # Errors
    ///
    /// Rejects invalid chunk coordinates, volume sizes and unknown states.
    pub fn record(&self, chunk: [i32; 2], states: &[StateId]) -> Result<Option<Document>, Error> {
        if states.len() != VOLUME {
            return Err(Error::Volume(states.len()));
        }
        self.scan(chunk, states, -4)
    }

    /// Encode fresh Nether or End points, with 16 sections starting at Y 0.
    ///
    /// # Errors
    ///
    /// Rejects invalid coordinates, incomplete volumes and unknown states.
    pub fn record_256(
        &self,
        chunk: [i32; 2],
        states: &[StateId],
    ) -> Result<Option<Document>, Error> {
        if states.len() != 65_536 {
            return Err(Error::Volume256(states.len()));
        }
        self.scan(chunk, states, 0)
    }

    fn scan(
        &self,
        chunk @ [cx, cz]: [i32; 2],
        states: &[StateId],
        first: i32,
    ) -> Result<Option<Document>, Error> {
        if chunk.iter().any(|v| !(-1_875_000..1_875_000).contains(v)) {
            return Err(Error::Chunk(chunk));
        }
        let mut sections = Compound::new();
        for (sy, blocks) in (first..).zip(states.as_chunks::<4096>().0) {
            let mut section = Section::default();
            // SectionPos.blocksInside() advances X, then Y, then Z. Hash
            // collisions make this order observable in the final list.
            for z in 0..16_u16 {
                for y in 0..16_u16 {
                    for x in 0..16_u16 {
                        let id = blocks[usize::from((y << 8) | (z << 4) | x)];
                        if let Some(kind) = self
                            .states
                            .get(usize::from(id.get()))
                            .ok_or(Error::State(id))?
                        {
                            section.add([x, y, z], *kind);
                        }
                    }
                }
            }
            if let Some(tag) = section.pack([cx * 16, sy * 16, cz * 16]) {
                sections.insert(sy.to_string(), tag);
            }
        }
        if sections.is_empty() {
            return Ok(None);
        }
        Ok(Some(Document {
            name: String::new(),
            root: Compound::from([
                ("DataVersion".into(), Tag::Int(DATA_VERSION)),
                ("Sections".into(), Tag::Compound(sections)),
            ]),
        }))
    }
}
