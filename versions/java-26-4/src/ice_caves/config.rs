//! Compile the pinned speleothem and crevasse providers before placement.

use super::{
    BARRIER, CARVABLE, CLUSTER, CREVASSE, Cell, DRIP_BASE, Error, IceCaves, LARGE, LARGE_BASE,
    LARGE_DRIPSTONE, Material, POINTED, Random, RandomSource, STONE, SULFUR_BASE, StateId, narrow,
};
use crate::heightmaps::{Kind, Rules, tag};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub(super) struct FloatRange(f32, f32);

impl FloatRange {
    fn load(spec: &Value, field: &'static str, min: f64, max: f64) -> Result<Self, Error> {
        let range = &spec[field];
        let low = range["min_inclusive"].as_f64().ok_or(Error::Field(field))?;
        let high = range["max_exclusive"].as_f64().ok_or(Error::Field(field))?;
        if range["type"] != "minecraft:uniform" || !(min..high).contains(&low) || high > max {
            return Err(Error::Field(field));
        }
        Ok(Self(narrow(low), narrow(high)))
    }
    pub(super) fn draw(self, random: &mut Random) -> f32 {
        random.next_float() * (self.1 - self.0) + self.0
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct IntRange(i32, i32);

impl IntRange {
    pub(super) fn load(
        spec: &Value,
        field: &'static str,
        min: i32,
        max: i32,
    ) -> Result<Self, Error> {
        let range = &spec[field];
        let value = |key: &str| {
            range[key]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or(Error::Field(field))
        };
        let low = value("min_inclusive")?;
        let high = value("max_inclusive")?;
        if range["type"] != "minecraft:uniform" || !(min..=high).contains(&low) || high > max {
            return Err(Error::Field(field));
        }
        Ok(Self(low, high))
    }
    pub(super) fn draw(self, random: &mut Random) -> Result<i32, Error> {
        Ok(random.next_int_bound(self.1 - self.0 + 1)? + self.0)
    }
}

#[derive(Debug)]
pub(super) struct Cluster {
    pub(super) height: IntRange,
    pub(super) density: FloatRange,
    pub(super) layer: IntRange,
}

impl Cluster {
    fn load(spec: &Value) -> Result<Self, Error> {
        let options = &spec["placement_options"];
        if spec["type"] != "minecraft:speleothem_cluster"
            || spec["base_block"] != "minecraft:packed_ice"
            || spec["pointed_block"] != "minecraft:icicle"
            || spec["chance_of_speleothem_at_max_distance_from_center"] != 0.1
            || spec["floor_to_ceiling_search_range"] != 32
            || spec["height_deviation"] != 3
            || spec["max_distance_from_center_affecting_height_bias"] != 8
            || spec["max_distance_from_edge_affecting_chance_of_speleothem"] != 3
            || options["allow_water_placement"] != false
            || options["base_block_transformer"] != "set_attached"
            || options["placement_mode"] != "ceiling_only"
            || spec["radius"] != 6
            || !spec["replaceable_blocks"]
                .as_array()
                .is_some_and(Vec::is_empty)
            || spec["wetness"] != 0.0
        {
            return Err(Error::Field(CLUSTER));
        }
        Self::providers(spec)
    }

    pub(super) fn providers(spec: &Value) -> Result<Self, Error> {
        Ok(Self {
            height: IntRange::load(spec, "height", 1, 32)?,
            density: FloatRange::load(spec, "density", 0.0, 1.0)?,
            layer: IntRange::load(spec, "speleothem_block_layer_thickness", 1, 32)?,
        })
    }
}

#[derive(Debug)]
pub(super) struct Large {
    pub(super) base: StateId,
    pub(super) replace: u8,
    pub(super) scale: FloatRange,
    pub(super) ceiling: FloatRange,
    pub(super) floor: FloatRange,
    pub(super) wind: FloatRange,
}

impl Large {
    fn load(data: &DataPack, blocks: &BlockRegistry, id: &'static str) -> Result<Self, Error> {
        let spec = &data.worldgen("feature", id)?;
        let (base, tag, replace) = if id == LARGE {
            (
                "minecraft:packed_ice",
                "#minecraft:large_icicle_replaceable",
                LARGE_BASE,
            )
        } else {
            (
                "minecraft:dripstone_block",
                "#minecraft:dripstone_replaceable_blocks",
                DRIP_BASE,
            )
        };
        let radius = &spec["column_radius"];
        if spec["type"] != "minecraft:large_speleothem"
            || spec["base_block"] != base
            || spec["replaceable_blocks"] != tag
            || spec
                .get("floor_to_ceiling_search_range")
                .is_some_and(|v| v != 30)
            || spec["min_bluntness_for_wind"] != 0.6
            || spec["min_radius_for_wind"] != 4
            || spec["max_column_radius_to_cave_height_ratio"] != 0.33
            || radius["type"] != "minecraft:clamped"
            || radius["min_inclusive"] != 3
            || radius["max_inclusive"] != 16
            || radius["source"]["type"] != "minecraft:uniform"
            || radius["source"]["min_inclusive"] != 3
            || radius["source"]["max_inclusive"] != 19
        {
            return Err(Error::Field(LARGE));
        }
        Ok(Self {
            base: blocks
                .default_state(base)
                .ok_or(Error::Field("large base"))?,
            replace,
            scale: FloatRange::load(spec, "height_scale", 0.0, 2.0)?,
            ceiling: FloatRange::load(spec, "stalactite_bluntness", 0.1, 1.0)?,
            floor: FloatRange::load(spec, "stalagmite_bluntness", 0.1, 1.0)?,
            wind: FloatRange::load(spec, "wind_speed", 0.0, 0.3)?,
        })
    }
}

#[derive(Debug)]
pub(super) struct Crevasse {
    pub(super) carve: IntRange,
    pub(super) fill: IntRange,
}

impl Crevasse {
    fn load(spec: &Value) -> Result<Self, Error> {
        if spec["type"] != "minecraft:crevasse"
            || spec["max_length"] != 16
            || spec["max_width"] != 4
            || spec["min_footprint"] != 10
            || spec["tapering"] != 0.6
            || spec["turn_factor"] != 0.05
            || spec["twistiness"] != 4.0
            || spec["cursor_surface_search_range"] != 8
            || spec["column_surface_search_range"] != 8
            || spec["carvable_blocks"]["type"] != "minecraft:matching_block_tag"
            || spec["carvable_blocks"]["tag"] != "minecraft:ice_crevasse_replaceables"
            || spec["acceptable_barrier"]["type"] != "minecraft:matching_block_tag"
            || spec["acceptable_barrier"]["tag"] != "minecraft:blocks_fluid_flow"
            || spec["surface_block"]["id"] != "minecraft:brittle_ice"
            || spec["surface_block"]["properties"]["age"] != "0"
            || spec["fill_block"]["id"] != "minecraft:water"
            || spec["fill_block"]["properties"]["level"] != "0"
        {
            return Err(Error::Field(CREVASSE));
        }
        Ok(Self {
            carve: IntRange::load(spec, "carve_depth", 1, 16)?,
            fill: IntRange::load(spec, "fill_depth", 1, 16)?,
        })
    }
}

fn cells(data: &DataPack, blocks: &BlockRegistry) -> Result<Box<[Cell]>, Error> {
    let predicates = Rules::load(data, blocks)?;
    let tags = [
        (tag(data, blocks, "blocks_fluid_flow")?, BARRIER),
        (tag(data, blocks, "ice_crevasse_replaceables")?, CARVABLE),
        (tag(data, blocks, "base_stone_overworld")?, STONE),
        (tag(data, blocks, "large_icicle_replaceable")?, LARGE_BASE),
        (
            tag(data, blocks, "dripstone_replaceable_blocks")?,
            DRIP_BASE,
        ),
        (
            tag(data, blocks, "sulfur_spike_replaceable_blocks")?,
            SULFUR_BASE,
        ),
    ];
    let mut out = Vec::with_capacity(blocks.state_count());
    for number in (0..=u16::MAX).take(blocks.state_count()) {
        let id = StateId::new(number);
        let block = blocks.state(id).ok_or(Error::Field("state"))?;
        let flags = predicates.predicates(id).ok_or(Error::Field("state"))?;
        let material = match block.name() {
            "minecraft:water" => Material::Water,
            "minecraft:lava" => Material::Lava,
            _ if !flags.matches(Kind::WorldSurface) => Material::Air,
            _ => Material::Other,
        };
        let mut mask = if block.name() == "minecraft:pointed_dripstone" {
            POINTED
        } else {
            0
        };
        for (names, bit) in &tags {
            if names.contains(block.name()) {
                mask |= bit;
            }
        }
        out.push(Cell {
            id,
            material,
            wet: flags.has_fluid(),
            mask,
        });
    }
    Ok(out.into_boxed_slice())
}

impl IceCaves {
    /// Compile cave features, their providers and block predicates.
    ///
    /// # Errors
    ///
    /// Rejects unsupported definitions, missing data or unknown states.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let block = |name| blocks.state_id(name, std::iter::empty::<(&str, &str)>());
        let mut points = [[StateId::new(0); 4]; 2];
        for (row, attached) in points.iter_mut().zip(["false", "true"]) {
            for (id, thickness) in row.iter_mut().zip(["tip", "frustum", "middle", "base"]) {
                *id = blocks.state_id(
                    "icicle",
                    [
                        ("attached", attached),
                        ("thickness", thickness),
                        ("vertical_direction", "down"),
                        ("waterlogged", "false"),
                    ],
                )?;
            }
        }
        Ok(Self {
            large: Large::load(data, blocks, LARGE)?,
            large_dripstone: Large::load(data, blocks, LARGE_DRIPSTONE)?,
            dripstone: super::spikes::Spikes::load(data, blocks, super::DRIP_CLUSTER)?,
            sulfur: super::spikes::Spikes::load(data, blocks, super::SULFUR_CLUSTER)?,
            cluster: Cluster::load(&data.worldgen("feature", CLUSTER)?)?,
            crevasse: Crevasse::load(&data.worldgen("feature", CREVASSE)?)?,
            cells: cells(data, blocks)?,
            points,
            packed: block("packed_ice")?,
            water: blocks.state_id("water", [("level", "0")])?,
            brittle: blocks.state_id("brittle_ice", [("age", "0")])?,
            air: block("air")?,
            void_air: block("void_air")?,
        })
    }
}
