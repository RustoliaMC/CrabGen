//! Resolve the vanilla block tags and state-dependent fluids once per registry.

use super::{Error, Kind, Rules};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, BlockState, StateId},
};
use std::collections::BTreeSet;

/// The 26.4 heightmap predicates and fluid flag for one state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Predicates(u8);

impl Predicates {
    const FLUID: u8 = 1 << Kind::ALL.len();

    /// Whether this block contributes to the requested map.
    #[must_use]
    pub const fn matches(self, kind: Kind) -> bool {
        self.0 & kind.bit() != 0
    }

    /// Whether this state has a nonempty fluid, including waterlogged blocks.
    #[must_use]
    pub const fn has_fluid(self) -> bool {
        self.0 & Self::FLUID != 0
    }

    pub(super) const fn mask(self) -> u8 {
        self.0 & !Self::FLUID
    }

    pub(super) fn dry(surface: bool, floor: bool, no_leaves: bool) -> Self {
        let mut bits = 0;
        if surface {
            bits |= Kind::WorldSurface.bit();
        }
        if floor {
            bits |= Kind::OceanFloor.bit() | Kind::MotionBlocking.bit();
        }
        if no_leaves {
            bits |= Kind::MotionBlockingNoLeaves.bit();
        }
        Self(bits)
    }

    pub(super) fn with_fluid(self) -> Self {
        // Waterlogged leaves still contribute to both motion heightmaps.
        Self(self.0 | Kind::MotionBlocking.bit() | Kind::MotionBlockingNoLeaves.bit() | Self::FLUID)
    }
}

impl Rules {
    /// Resolve all block and fluid predicates from one verified cache.
    /// Supply the [`BlockRegistry`] loaded from that same cache.
    ///
    /// # Errors
    ///
    /// Rejects missing or malformed tag data and unregistered tag members.
    pub fn load(pack: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let air = tag(pack, registry, "air")?;
        let motion = tag(pack, registry, "blocks_motion_in_heightmap")?;
        let no_leaves = tag(pack, registry, "blocks_motion_in_heightmap_no_leaves")?;
        let mut entries = Vec::with_capacity(registry.state_count());
        for number in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(number);
            let state = registry.state(id).ok_or(Error::UnknownState(id))?;
            let name = state.name();
            let dry = Predicates::dry(
                !air.contains(name),
                motion.contains(name),
                no_leaves.contains(name),
            );
            entries.push(if fluid_present(state) {
                dry.with_fluid()
            } else {
                dry
            });
        }
        Ok(Self {
            entries: entries.into_boxed_slice(),
        })
    }
}

// The blocks report lists state properties but omits the resulting fluid.
// HeightmapVectors checks this rule against every registered 26.4 state.
fn fluid_present(state: BlockState<'_>) -> bool {
    matches!(
        state.name(),
        "minecraft:water"
            | "minecraft:lava"
            | "minecraft:bubble_column"
            | "minecraft:kelp"
            | "minecraft:kelp_plant"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
    ) || state
        .properties()
        .any(|pair| pair == ("waterlogged", "true"))
}

// This pinned profile contains only required string entries in these tags.
// Expand nested tag references once without recursive calls or filesystem I/O.
/// Resolve the member names of a block tag, including nested tags.
///
/// # Errors
/// Rejects malformed references and blocks absent from the registry.
pub fn tag(
    pack: &DataPack,
    registry: &BlockRegistry,
    root: &str,
) -> Result<BTreeSet<String>, Error> {
    let mut todo = vec![root.to_owned()];
    let mut seen = BTreeSet::new();
    let mut blocks = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let data = pack.json(&format!("data/minecraft/tags/block/{id}.json"))?;
        let values = data
            .get("values")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| Error::Tag(id.clone()))?;
        for value in values {
            let entry = value.as_str().ok_or_else(|| Error::Tag(id.clone()))?;
            if let Some(child) = entry.strip_prefix("#minecraft:") {
                todo.push(child.to_owned());
            } else if entry.starts_with("minecraft:") && registry.default_state(entry).is_some() {
                blocks.insert(entry.to_owned());
            } else {
                return Err(Error::Tag(id));
            }
        }
    }
    Ok(blocks)
}
