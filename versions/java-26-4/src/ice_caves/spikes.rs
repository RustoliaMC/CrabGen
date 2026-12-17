//! Common growth and base patches for dripstone and sulfur spikes.

mod cluster;

use super::{
    DRIP_BASE, DRIP_CLUSTER, Error, IceCaves, Material, OreWorld, Pos, Random, RandomSource,
    SULFUR_BASE, StateId,
    config::{Cluster, IntRange},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};

const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

#[derive(Debug)]
pub(super) struct Spikes {
    base: StateId,
    replace: u8,
    points: [[[StateId; 5]; 2]; 2],
    settings: Cluster,
    radius: IntRange,
    pools: bool,
}

impl Spikes {
    pub(super) fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        id: &'static str,
    ) -> Result<Self, Error> {
        let pools = id == DRIP_CLUSTER;
        let (name, pointed, tag, replace) = if pools {
            (
                "minecraft:dripstone_block",
                "minecraft:pointed_dripstone",
                "#minecraft:dripstone_replaceable_blocks",
                DRIP_BASE,
            )
        } else {
            (
                "minecraft:sulfur",
                "minecraft:sulfur_spike",
                "#minecraft:sulfur_spike_replaceable_blocks",
                SULFUR_BASE,
            )
        };
        let spec = &data.worldgen("feature", id)?;
        let wet = &spec["wetness"];
        let wetness_ok = if pools {
            wet["type"] == "minecraft:clamped_normal"
                && wet["deviation"] == 0.3
                && wet["min"] == 0.1
                && wet["mean"] == 0.1
                && wet["max"] == 0.9
        } else {
            wet == 0.0
        };
        if !wetness_ok
            || spec["type"] != "minecraft:speleothem_cluster"
            || spec["base_block"] != name
            || spec["pointed_block"] != pointed
            || spec["replaceable_blocks"] != tag
            || spec["chance_of_speleothem_at_max_distance_from_center"] != 0.1
            || spec["floor_to_ceiling_search_range"] != 12
            || spec["height_deviation"] != 3
            || spec["max_distance_from_center_affecting_height_bias"] != 8
            || spec["max_distance_from_edge_affecting_chance_of_speleothem"] != 3
            || spec["max_stalagmite_stalactite_height_diff"] != 1
            || spec.get("placement_options").is_some()
        {
            return Err(Error::Field(id));
        }
        let selector = data.worldgen("feature", pointed)?;
        let children = selector["features"]
            .as_array()
            .filter(|items| items.len() == 2)
            .ok_or(Error::Field("pointed selector"))?;
        if selector["type"] != "minecraft:simple_random_selector"
            || children.iter().any(|entry| {
                let leaf = &entry["feature"];
                leaf["type"] != "minecraft:speleothem"
                    || leaf["base_block"] != name
                    || leaf["pointed_block"] != pointed
                    || leaf["replaceable_blocks"] != tag
                    || leaf.as_object().is_none_or(|obj| obj.len() != 4)
            })
        {
            return Err(Error::Field("pointed selector"));
        }
        let points = Self::resolve_points(blocks, pointed)?;
        Ok(Self {
            base: blocks
                .default_state(name)
                .ok_or(Error::Field("spike base"))?,
            replace,
            points,
            pools,
            settings: Cluster::providers(spec)?,
            radius: IntRange::load(spec, "radius", 1, 8)?,
        })
    }

    fn resolve_points(
        blocks: &BlockRegistry,
        pointed: &str,
    ) -> Result<[[[StateId; 5]; 2]; 2], Error> {
        let mut points = [[[StateId::new(0); 5]; 2]; 2];
        for (row, vertical) in points.iter_mut().zip(["down", "up"]) {
            for (column, fluid) in row.iter_mut().zip(["false", "true"]) {
                for (state, thickness) in
                    column
                        .iter_mut()
                        .zip(["tip", "tip_merge", "frustum", "middle", "base"])
                {
                    *state = blocks.state_id(
                        pointed,
                        [
                            ("vertical_direction", vertical),
                            ("waterlogged", fluid),
                            ("thickness", thickness),
                        ],
                    )?;
                }
            }
        }
        Ok(points)
    }

    fn supports(&self, rules: &IceCaves, world: &impl OreWorld, pos: Pos) -> Result<bool, Error> {
        let cell = rules.read(world, pos)?;
        Ok(cell.id == self.base || cell.has(self.replace))
    }

    fn replace(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        pos: Pos,
    ) -> Result<bool, Error> {
        if !rules.read(world, pos)?.has(self.replace) {
            return Ok(false);
        }
        IceCaves::write(world, pos, self.base)?;
        Ok(true)
    }

    fn grow(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        [x, y, z]: Pos,
        step: i32,
        count: i32,
        merge: bool,
    ) -> Result<(), Error> {
        if count == 0 || !self.supports(rules, world, [x, y - step, z])? {
            return Ok(());
        }
        for i in 0..count {
            let shape = match count - i {
                1 => usize::from(merge),
                2 => 2,
                _ if i == 0 => 4,
                _ => 3,
            };
            let pos = [x, y + i * step, z];
            let old = rules.read(world, pos)?;
            let waterlogged = old.wet && old.material != Material::Lava;
            let state = self.points[usize::from(step > 0)][usize::from(waterlogged)][shape];
            IceCaves::write(world, pos, state)?;
        }
        Ok(())
    }

    pub(super) fn single(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        at @ [x, y, z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let above = self.supports(rules, world, [x, y + 1, z])?;
        let below = self.supports(rules, world, [x, y - 1, z])?;
        let step = match (above, below) {
            (false, false) => return Ok(false),
            (true, true) => {
                if random.next_bool() {
                    -1
                } else {
                    1
                }
            }
            (true, false) => -1,
            (false, true) => 1,
        };
        let base = y - step;
        self.replace(rules, world, [x, base, z])?;
        for [dx, dz] in SIDES {
            if random.next_float() > 0.7 {
                continue;
            }
            let mut pos = [x + dx, base, z + dz];
            self.replace(rules, world, pos)?;
            for _ in 0..2 {
                if random.next_float() > 0.5 {
                    break;
                }
                // Follow-up steps can turn along any of the six axes.
                let dir = match random.next_int_bound(6)? {
                    0 => [0, -1, 0],
                    1 => [0, 1, 0],
                    2 => [0, 0, -1],
                    3 => [0, 0, 1],
                    4 => [-1, 0, 0],
                    _ => [1, 0, 0],
                };
                for (v, d) in pos.iter_mut().zip(dir) {
                    *v += d;
                }
                self.replace(rules, world, pos)?;
            }
        }
        let tall = random.next_float() < 0.2 && rules.read(world, [x, y + step, z])?.open();
        self.grow(rules, world, at, step, 1 + i32::from(tall), false)?;
        Ok(true)
    }
}
