//! Shared collision and neighbor rules for the two initial placement paths.

use super::marine::{Neighbor, Wall};
use super::{BTreeMap, BTreeSet, BlockRegistry, DataPack, Error, StateId, states};

#[derive(Clone, Copy, Debug)]
pub(super) struct Spike {
    pub up: bool,
    pub tip: bool,
    pub merged: bool,
    pub variants: [StateId; 5],
    pub logged: StateId,
}

#[derive(Debug)]
pub(super) struct Catalog {
    pub air: StateId,
    neighbors: Box<[Neighbor]>,
    pub walls: BTreeMap<Wall, StateId>,
    pub states: states::States,
    pub barrier: StateId,
    pub water: StateId,
    pub lava: StateId,
    pub spike: StateId,
    pub potent: StateId,
    pub magma: StateId,
    pub geyser: [StateId; 4],
    pub spikes: BTreeMap<StateId, Spike>,
    pub snowy: BTreeMap<StateId, [StateId; 2]>,
    pub snow: [StateId; 2],
    pub loot: BTreeSet<StateId>,
    full: Box<[bool]>,
}

impl Catalog {
    pub(super) fn new(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        let states = states::States::load(data, registry)?;
        let logs = crate::heightmaps::tag(data, registry, "logs")
            .map_err(crate::decoration::Error::from)?;
        let mut spikes = BTreeMap::new();
        let mut snowy = BTreeMap::new();
        let mut full = Vec::with_capacity(registry.state_count());
        let mut neighbors = Vec::with_capacity(registry.state_count());
        let mut walls = BTreeMap::new();
        let mut loot = BTreeSet::new();
        let state = |key| registry.default_state(key).ok_or(Error::Field(key));
        for raw in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(raw);
            let block = registry.state(id).ok_or(Error::Field("block"))?;
            let name = block.name().trim_start_matches("minecraft:");
            // Template ordering uses a fixed full collision cube. Both
            // support faces can also be sturdy on a shorter shape.
            let info = states.get(id)?;
            let neighbor = Neighbor::new(registry, id, info, logs.contains(block.name()))?;
            if let Some(wall) = neighbor.wall() {
                walls.insert(wall, id);
            }
            neighbors.push(neighbor);
            full.push(match name {
                "honey_block" | "mud" | "soul_sand" | "snow" => false,
                "chorus_flower" => true,
                _ if name.ends_with("shulker_box") => false,
                _ if name.ends_with("_leaves") => true,
                _ => info.has(states::UP) && info.has(states::DOWN),
            });
            if !block.is_default() && name != "sulfur_spike" {
                continue;
            }
            match name {
                "grass_block" | "podzol" | "mycelium" => {
                    snowy.insert(
                        id,
                        [
                            registry.state_id(name, [("snowy", "false")])?,
                            registry.state_id(name, [("snowy", "true")])?,
                        ],
                    );
                }
                "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" | "hopper"
                | "crafter" | "decorated_pot" => {
                    loot.insert(id);
                }
                "sulfur_spike" => {
                    spikes.insert(id, Spike::new(registry, id)?);
                }
                _ if name.ends_with("shulker_box") || name.ends_with("copper_chest") => {
                    loot.insert(id);
                }
                _ => {}
            }
        }
        let geyser = |value| registry.state_id("potent_sulfur", [("potent_sulfur_state", value)]);
        Ok(Self {
            air: state("air")?,
            neighbors: neighbors.into_boxed_slice(),
            walls,
            states,
            spikes,
            snowy,
            full: full.into_boxed_slice(),
            loot,
            barrier: state("barrier")?,
            water: state("water")?,
            lava: state("lava")?,
            spike: state("sulfur_spike")?,
            potent: state("potent_sulfur")?,
            magma: state("magma_block")?,
            snow: [state("snow_block")?, state("snow")?],
            geyser: [
                geyser("dry")?,
                geyser("continuous")?,
                geyser("dormant")?,
                geyser("wet")?,
            ],
        })
    }

    pub(super) fn full(&self, id: StateId) -> Result<bool, Error> {
        self.full
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("state"))
    }

    pub(super) fn neighbor(&self, id: StateId) -> Result<Neighbor, Error> {
        self.neighbors
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("neighbor"))
    }
}

impl Spike {
    fn new(registry: &BlockRegistry, id: StateId) -> Result<Self, Error> {
        let state = registry.state(id).ok_or(Error::Field("sulfur_spike"))?;
        let property = |key| {
            state
                .properties()
                .find_map(|(k, v)| (k == key).then_some(v))
                .ok_or(Error::Field(key))
        };
        let direction = property("vertical_direction")?;
        let wet = property("waterlogged")?;
        let thickness = property("thickness")?;
        let lookup = |shape, liquid| {
            registry.state_id(
                "sulfur_spike",
                [
                    ("vertical_direction", direction),
                    ("waterlogged", liquid),
                    ("thickness", shape),
                ],
            )
        };
        Ok(Self {
            up: direction == "up",
            tip: matches!(thickness, "tip" | "tip_merge"),
            merged: thickness == "tip_merge",
            variants: [
                lookup("tip", wet)?,
                lookup("tip_merge", wet)?,
                lookup("frustum", wet)?,
                lookup("base", wet)?,
                lookup("middle", wet)?,
            ],
            logged: lookup(thickness, "true")?,
        })
    }
}
