//! Resolve the stock light predicates once, before propagation.

use super::{Error, Rules, faces};
use crate::heightmaps;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, BlockState, StateId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Optics {
    pub(super) air: bool,
    pub(super) dampening: u8,
    pub(super) emission: u8,
    pub(super) faces: [u8; 6],
}

impl Rules {
    /// Compile state properties for a verified 26.4 registry.
    ///
    /// # Errors
    ///
    /// Requires the 26.4 block report, matching vanilla tags and a dense
    /// state registry including the standard air and stone states.
    pub fn load(pack: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let heights = heightmaps::Rules::load(pack, blocks)?;
        let mut masks = faces::Masks::new();
        let mut states = Vec::with_capacity(blocks.state_count());
        for value in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(value);
            let state = blocks.state(id).ok_or(Error::UnknownState(id))?;
            let tags = heights.predicates(id).ok_or(Error::UnknownState(id))?;
            let block = Block {
                state,
                name: state.name().trim_start_matches("minecraft:"),
            };
            let optics = Optics {
                air: !tags.matches(heightmaps::Kind::WorldSurface),
                dampening: block.dampening(tags),
                emission: block.emission(),
                faces: masks.resolve(block)?,
            };
            if optics.emission > 15 {
                return Err(Error::Registry);
            }
            states.push(optics);
        }
        let air = blocks.default_state("air").ok_or(Error::Registry)?;
        let stone = blocks.default_state("stone").ok_or(Error::Registry)?;
        let boundary = states[usize::from(stone.get())];
        let outside = states[usize::from(air.get())];
        if boundary.dampening != 15
            || boundary.emission != 0
            || !outside.air
            || outside.dampening != 0
            || outside.emission != 0
            || outside.faces != [0; 6]
        {
            return Err(Error::Registry);
        }
        Ok(Self {
            air,
            stone,
            states: states.into_boxed_slice(),
            occluded: masks.table(),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Block<'a> {
    pub(super) state: BlockState<'a>,
    pub(super) name: &'a str,
}

impl<'a> Block<'a> {
    pub(super) fn get(self, property: &str) -> &'a str {
        self.state
            .properties()
            .find_map(|(k, v)| (k == property).then_some(v))
            .unwrap_or_default()
    }

    pub(super) fn number(self, property: &str) -> u8 {
        self.get(property).parse::<u8>().unwrap_or_default().min(15)
    }

    fn attached(self) -> bool {
        self.state
            .properties()
            .any(|(name, value)| name != "waterlogged" && value == "true")
    }

    fn dampening(self, tags: heightmaps::Predicates) -> u8 {
        let name = self.name;
        if (name.ends_with("_slab") && self.get("type") == "double")
            || (name == "snow" && self.get("layers") == "8")
            || (matches!(name, "piston" | "sticky_piston") && self.get("extended") == "false")
        {
            return 15;
        }
        // Grates transmit direct sky even in their waterlogged state.
        if name.ends_with("copper_grate") {
            return 0;
        }
        if tags.has_fluid()
            || name.ends_with("_leaves")
            || name.ends_with("shulker_box")
            || matches!(
                name,
                "beacon"
                    | "brittle_ice"
                    | "chorus_flower"
                    | "chorus_plant"
                    | "cobweb"
                    | "end_gateway"
                    | "frosted_ice"
                    | "honey_block"
                    | "ice"
                    | "mangrove_roots"
                    | "powder_snow"
                    | "sculk_shrieker"
                    | "slime_block"
                    | "spawner"
                    | "test_instance_block"
                    | "trial_spawner"
                    | "vault"
            )
        {
            return 1;
        }
        if matches!(name, "resin_clump" | "sculk_vein") {
            return u8::from(!self.attached());
        }
        if tags.matches(heightmaps::Kind::OceanFloor) && !self.transparent() {
            15
        } else {
            0
        }
    }

    // Narrow the heightmap's motion tag to fully light-blocking states.
    fn transparent(self) -> bool {
        const PARTIAL: &[&str] = &[
            "_slab",
            "_shelf",
            "_stairs",
            "_fence",
            "_wall",
            "_door",
            "_trapdoor",
            "_pane",
            "_carpet",
            "_bed",
            "_button",
            "_gate",
            "_sign",
            "_pressure_plate",
            "_banner",
            "_cake",
            "_stained_glass",
            "_bars",
            "_chest",
            "_chain",
            "_cauldron",
            "_amethyst_bud",
            "_coral",
            "_fan",
            "_rod",
            "_campfire",
            "_anvil",
            "copper_lantern",
        ];
        PARTIAL.iter().any(|s| self.name.ends_with(s))
            || matches!(
                self.name,
                "amethyst_cluster"
                    | "anvil"
                    | "bamboo"
                    | "barrier"
                    | "bell"
                    | "brewing_stand"
                    | "cactus"
                    | "cake"
                    | "calibrated_sculk_sensor"
                    | "campfire"
                    | "cauldron"
                    | "chest"
                    | "composter"
                    | "conduit"
                    | "daylight_detector"
                    | "decorated_pot"
                    | "dirt_path"
                    | "dragon_egg"
                    | "dried_ghast"
                    | "enchanting_table"
                    | "end_portal_frame"
                    | "farmland"
                    | "glass"
                    | "grindstone"
                    | "hopper"
                    | "icicle"
                    | "lantern"
                    | "lectern"
                    | "moving_piston"
                    | "piston"
                    | "sticky_piston"
                    | "piston_head"
                    | "pointed_dripstone"
                    | "sculk_sensor"
                    | "sniffer_egg"
                    | "soul_lantern"
                    | "stonecutter"
                    | "sulfur_spike"
                    | "turtle_egg"
            )
    }

    fn emission(self) -> u8 {
        let lit = |level| if self.get("lit") == "true" { level } else { 0 };
        match self.name {
            "brewing_stand"
            | "brown_mushroom"
            | "calibrated_sculk_sensor"
            | "dragon_egg"
            | "end_portal_frame"
            | "sculk_sensor"
            | "small_amethyst_bud" => 1,
            "firefly_bush" | "medium_amethyst_bud" => 2,
            "magma_block" => 3,
            "ice_crystal" | "large_amethyst_bud" => 4,
            "amethyst_cluster" => 5,
            "sculk_catalyst" => 6,
            "enchanting_table" | "ender_chest" => 7,
            "crying_obsidian" | "soul_fire" | "soul_lantern" | "soul_torch" | "soul_wall_torch" => {
                10
            }
            "nether_portal" => 11,
            "copper_torch" | "copper_wall_torch" | "end_rod" | "torch" | "wall_torch" => 14,
            "beacon" | "conduit" | "end_gateway" | "end_portal" | "fire" | "glowstone"
            | "jack_o_lantern" | "lantern" | "lava" | "lava_cauldron" | "sea_lantern"
            | "shroomlight" => 15,
            "light" => self.number("level"),
            "glow_lichen" => 7 * u8::from(self.attached()),
            "respawn_anchor" => (4 * self.number("charges")).saturating_sub(1),
            "sea_pickle" if self.get("waterlogged") == "true" => 3 * (self.number("pickles") + 1),
            "trial_spawner" => match self.get("trial_spawner_state") {
                "inactive" | "cooldown" => 0,
                "waiting_for_players" => 4,
                _ => 8,
            },
            "vault" => {
                if self.get("vault_state") == "inactive" {
                    6
                } else {
                    12
                }
            }
            "redstone_torch" | "redstone_wall_torch" => lit(7),
            "redstone_ore" | "deepslate_redstone_ore" => lit(9),
            "soul_campfire" => lit(10),
            "blast_furnace" | "furnace" | "smoker" => lit(13),
            "campfire" | "redstone_lamp" => lit(15),
            "cave_vines" | "cave_vines_plant" => 14 * u8::from(self.get("berries") == "true"),
            name if name.ends_with("candle_cake") => lit(3),
            name if name.ends_with("candle") => lit(3 * self.number("candles")),
            name if name.ends_with("copper_lantern") || name.ends_with("_froglight") => 15,
            name if name.ends_with("copper_bulb") => lit(match name.trim_start_matches("waxed_") {
                "oxidized_copper_bulb" => 4,
                "weathered_copper_bulb" => 8,
                "exposed_copper_bulb" => 12,
                _ => 15,
            }),
            _ => 0,
        }
    }
}
