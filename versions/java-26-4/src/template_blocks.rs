//! Ordered Java Edition 26.4 template processing and live placement.
//!
//! See [`Settings`] for palette streams, clipping, shape and liquid rules.

pub(crate) mod archaeology;
mod catalog;
mod jigsaw;
mod marine;
mod placement;
pub(crate) mod pool;
mod shapes;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, states},
    ores::{self, OreWorld},
    templates::{self, Bounds, Mirror, Rotation, Template, Transform},
};
use catalog::Catalog;
use crabgen_data::{
    DataPack,
    blocks::{self, BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::random::{
    InvalidBound, LegacyRandom, RandomSource, WorldgenRandom, Xoroshiro, coordinate_seed,
};
pub use jigsaw::JigsawReplacement;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Invalid template resource, placement data or live operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A placement effect supplied an invalid block entity or unsupported resident.
    #[error(transparent)]
    Payload(#[from] crate::template_entities::Error),
    /// The supplied cache lacks a required template.
    #[error("missing structure template {0}")]
    MissingTemplate(String),
    /// Malformed data or failed transform.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A named processor lacks a supported implementation.
    #[error("unsupported template processor {0}")]
    Processor(String),
    /// The input or a processor introduced an invalid field.
    #[error("invalid template placement field {0}")]
    Field(&'static str),
    /// A processor emitted a state with no prepared transform.
    #[error("missing template state transform for {0:?}")]
    Transform(StateId),
    /// An entity needs a rotation rule beyond this provider's coverage.
    #[error("unsupported template entity {0}")]
    Entity(String),
    /// The placement context or a block lookup is unavailable.
    #[error(transparent)]
    Context(#[from] decoration::Error),
    /// The supplied palette or a block property is invalid.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// Random selection has an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Live block placement failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// The caller could not complete a side effect.
    #[error("template effect failed at {0:?}")]
    Effect(Pos),
}

/// Immediate effect requests in stock placement order. Coordinates are absolute.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    /// Supply a chest loot table from a shipwreck or ocean ruin marker.
    Loot {
        /// Absolute chest position.
        at: Pos,
        /// Namespaced stock loot table.
        table: &'static str,
        /// Signed seed from the current decoration slot.
        loot_seed: i64,
    },
    /// Spawn a persistent drowned at the horizontal block center.
    Drowned(Pos),
    /// Insert one persistent resident at a mansion data marker.
    Mansion {
        /// Marker position. Spawn at the horizontal center of the block.
        at: Pos,
        /// Finalized outcome of the region draws.
        profile: crate::mansion_blocks::Resident,
    },
    /// Schedule a normal priority fluid update.
    FluidTick {
        /// Fluid position.
        at: Pos,
        /// Default block state of water or lava.
        state: StateId,
        /// Delay in game ticks.
        delay: u32,
    },
    /// Schedule a normal priority block update.
    BlockTick {
        /// Block position.
        at: Pos,
        /// Default block state.
        state: StateId,
        /// Delay in game ticks.
        delay: u32,
    },
    /// Load the template payload immediately after the barrier and state writes.
    BlockEntity {
        /// Block position.
        at: Pos,
        /// Newly placed oriented state.
        state: StateId,
        /// Local data with any assigned container seed.
        nbt: Box<Compound>,
    },
    /// Notify neighbors after shape reconciliation.
    Neighbors {
        /// Updated block position.
        at: Pos,
        /// Final shape state.
        state: StateId,
    },
    /// Mark the loaded block entity changed after its shape pass.
    Changed(Pos),
    /// Request a jigsaw pool resident after its piece's writes.
    PoolEntity {
        /// Transformed integer clipping anchor.
        anchor: Pos,
        /// Placement payload, with transformed pose and no source UUID.
        nbt: Box<Compound>,
        /// True for mobs requiring structure spawn finalization.
        finalize: bool,
    },
    /// Spawn a villager or zombie villager from a template.
    Entity {
        /// Transformed integer clipping anchor.
        anchor: Pos,
        /// Updated position and rotation with source UUID removed.
        nbt: Box<Compound>,
    },
    /// Apply the igloo chest loot table at a data marker.
    IglooChest {
        /// Position of the chest beneath the marker.
        at: Pos,
        /// Seed from the current decoration slot.
        loot_seed: i64,
    },
}

/// Source for palette selection, including single-palette draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteSource {
    /// Consume the supplied decoration stream.
    Decoration,
    /// Create a local legacy stream from the placement origin.
    Origin,
}

/// Controls for a single placement.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Translation, pivot, mirror and rotation.
    pub transform: Transform,
    /// Inclusive block clip, or no clip for a feature.
    pub clip: Option<Bounds>,
    /// Source of the palette choice.
    pub palette: PaletteSource,
    /// Preserve source water on supported waterloggable blocks.
    pub waterlogging: bool,
    /// Suppress entities stored in the template.
    pub ignore_entities: bool,
    /// Skip the edge and neighbor shape passes.
    pub known_shape: bool,
}

/// A processor sees the original local block and the current world position.
/// State orientation is applied after the final processor pass.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// Local or absolute X, Y, Z depending on the stage.
    pub at: Pos,
    /// Registry state before the placement mirror and rotation.
    pub state: StateId,
    /// Optional block entity data.
    pub nbt: Option<Compound>,
}

/// One ordered processor. Rejected blocks skip later processors.
pub trait Processor<W: OreWorld> {
    /// A whole-piece processor needs the untrimmed input before clipping.
    fn entire_piece(&self) -> bool {
        false
    }

    /// Visit a single input. Return false to discard it.
    ///
    /// # Errors
    /// Return an error for invalid inputs or missing context.
    fn process(
        &mut self,
        world: &W,
        settings: &Settings,
        original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error>;

    /// Process all retained input pairs before the first world write.
    ///
    /// # Errors
    /// Return an error if the final pass cannot complete.
    fn finish(
        &mut self,
        _world: &W,
        _settings: &Settings,
        _original: &[Info],
        _current: &mut Vec<Info>,
    ) -> Result<(), Error> {
        Ok(())
    }
}

/// A stock block-ignore processor matching all states of the named blocks.
#[derive(Debug)]
pub struct Ignore {
    states: BTreeSet<StateId>,
}

impl Ignore {
    /// Compile a named block-ignore processor.
    ///
    /// # Errors
    /// Returns an error for an unsupported processor or missing block.
    pub fn new(registry: &BlockRegistry, id: &str, names: &[&str]) -> Result<Self, Error> {
        if id != "minecraft:block_ignore" {
            return Err(Error::Processor(id.into()));
        }
        let mut states = BTreeSet::new();
        let names = names
            .iter()
            .map(|&name| {
                let state = registry
                    .default_state(name)
                    .ok_or_else(|| blocks::Error::UnknownBlock(name.into()))?;
                Ok(registry
                    .state(state)
                    .ok_or(Error::Field("ignored block"))?
                    .name())
            })
            .collect::<Result<BTreeSet<_>, Error>>()?;
        for raw in (0..=u16::MAX).take(registry.state_count()) {
            let state = StateId::new(raw);
            if names.contains(registry.state(state).ok_or(Error::Field("state"))?.name()) {
                states.insert(state);
            }
        }
        Ok(Self { states })
    }

    /// True when this state should be discarded during processing.
    #[must_use]
    pub fn matches(&self, state: StateId) -> bool {
        self.states.contains(&state)
    }
}

impl<W: OreWorld> Processor<W> for &Ignore {
    fn process(
        &mut self,
        _world: &W,
        _settings: &Settings,
        _original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        Ok(!self.matches(current.state))
    }
}

/// Immutable template, ordered palette indices and transforms.
#[derive(Debug)]
pub struct Prepared {
    template: Template,
    catalog: Arc<Catalog>,
    order: Vec<Vec<usize>>,
    transforms: BTreeMap<StateId, [StateId; 12]>,
}

impl Prepared {
    pub(crate) fn state_info(&self, id: StateId) -> Result<states::Info, Error> {
        Ok(self.catalog.states.get(id)?)
    }

    /// Prepare several templates in input order with one shared block catalog.
    ///
    /// # Errors
    /// Rejects missing templates, invalid states and unresolved dependencies.
    pub fn load_many(
        data: &DataPack,
        registry: &BlockRegistry,
        ids: &[&str],
    ) -> Result<Vec<Self>, Error> {
        let catalog = Arc::new(Catalog::new(data, registry)?);
        ids.iter()
            .map(|id| Self::new(read(data, registry, id)?, registry, Arc::clone(&catalog)))
            .collect()
    }

    /// Read an input in vanilla's ordered sequence for a given palette.
    /// The result contains local positions and untransformed states.
    ///
    /// # Errors
    /// Returns an error if the selected palette is absent.
    pub fn ordered(&self, index: usize) -> Result<impl Iterator<Item = Info> + '_, Error> {
        let order = self.order.get(index).ok_or(Error::Field("palette index"))?;
        let palette = &self.template.palettes()[index];
        Ok(order.iter().map(move |&i| {
            let block = &self.template.blocks()[i];
            Info {
                at: block.position,
                state: palette[block.palette_index],
                nbt: block.nbt.clone(),
            }
        }))
    }

    /// Load and validate one stock template.
    ///
    /// # Errors
    /// Rejects missing templates, invalid states and unresolved dependencies.
    pub fn load(data: &DataPack, registry: &BlockRegistry, id: &str) -> Result<Self, Error> {
        let template = read(data, registry, id)?;
        Self::new(template, registry, Arc::new(Catalog::new(data, registry)?))
    }

    /// Unrotated dimensions in blocks.
    #[must_use]
    pub fn size(&self) -> Pos {
        self.template.size()
    }

    /// Retrieve the original template for data marker handling.
    #[must_use]
    pub fn template(&self) -> &Template {
        &self.template
    }

    /// Bind a possible replacement state before running a custom processor.
    ///
    /// # Errors
    /// Returns an error for invalid or unrepresentable state transforms.
    pub fn bind(&mut self, registry: &BlockRegistry, id: StateId) -> Result<(), Error> {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.transforms.entry(id) {
            let mut states = [id; 12];
            for mirror in [Mirror::None, Mirror::LeftRight, Mirror::FrontBack] {
                for rotation in [
                    Rotation::None,
                    Rotation::Clockwise90,
                    Rotation::Clockwise180,
                    Rotation::Counterclockwise90,
                ] {
                    let transform = Transform {
                        mirror,
                        rotation,
                        ..Transform::default()
                    };
                    states[variant(transform)] = transform.state(registry, id)?;
                }
            }
            slot.insert(states);
        }
        Ok(())
    }

    fn new(
        template: Template,
        registry: &BlockRegistry,
        catalog: Arc<Catalog>,
    ) -> Result<Self, Error> {
        let mut order = Vec::with_capacity(template.palettes().len());
        let mut seen = BTreeSet::new();
        for palette in template.palettes() {
            let mut keyed = Vec::with_capacity(template.blocks().len());
            for (i, block) in template.blocks().iter().enumerate() {
                let state = palette[block.palette_index];
                seen.insert(state);
                let group = if block.nbt.is_some() {
                    2
                } else {
                    u8::from(!catalog.full(state)?)
                };
                let [x, y, z] = block.position;
                keyed.push(((group, y, x, z), i));
            }
            keyed.sort_unstable();
            order.push(keyed.into_iter().map(|(_, i)| i).collect());
        }
        let mut result = Self {
            template,
            catalog,
            order,
            transforms: BTreeMap::new(),
        };
        for id in seen {
            result.bind(registry, id)?;
        }
        Ok(result)
    }
}

fn read(data: &DataPack, registry: &BlockRegistry, id: &str) -> Result<Template, Error> {
    match Template::load(data, registry, id) {
        Err(templates::Error::Data(crabgen_data::Error::Missing(_))) => {
            Err(Error::MissingTemplate(id.into()))
        }
        other => Ok(other?),
    }
}

fn variant(transform: Transform) -> usize {
    let base = match transform.mirror {
        Mirror::None => 0,
        Mirror::LeftRight => 4,
        Mirror::FrontBack => 8,
    };
    base + match transform.rotation {
        Rotation::None => 0,
        Rotation::Clockwise90 => 1,
        Rotation::Clockwise180 => 2,
        Rotation::Counterclockwise90 => 3,
    }
}

struct Placement<'a, W, F> {
    template: &'a Prepared,
    world: &'a mut W,
    random: &'a mut Random,
    settings: Settings,
    sink: &'a mut F,
}
