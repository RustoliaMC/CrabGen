//! Giant mushroom caps are deterministic. Compile their ordered offsets
//! and exposed face combinations once, then test replacement in the world.

use super::{Attempt, BlockRegistry, Error, Pos, RandomSource, StateId, TreeWorld, up};
use crate::feature_values::{replace, state};
use serde_json::Value;

#[derive(Debug)]
pub(super) struct Mushroom {
    red: bool,
    stem: StateId,
    cap: Vec<(Pos, StateId)>,
    radius: i32,
}

impl Mushroom {
    pub(super) fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let red = raw["type"] == "minecraft:huge_red_mushroom";
        let ground = if red {
            "minecraft:huge_red_mushroom_can_place_on"
        } else {
            "minecraft:huge_brown_mushroom_can_place_on"
        };
        let test = &raw["can_place_on"];
        if test["type"] != "minecraft:matching_block_tag" || test["tag"] != ground {
            return Err(Error::Field("mushroom base"));
        }
        let radius = raw
            .get("foliage_radius")
            .map_or(Some(2), Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .filter(|r| (2..=3).contains(r))
            .ok_or(Error::Field("mushroom radius"))?;
        let source = state(blocks, &raw["cap_provider"])?;
        let mut cap = Vec::new();
        let first = if red { -3 } else { 0 };
        for y in first..=0 {
            let r = radius - i32::from(red && y == 0);
            for x in -r..=r {
                for z in -r..=r {
                    let edge_x = x.abs() == r;
                    let edge_z = z.abs() == r;
                    if (red && y < 0 && edge_x == edge_z) || (!red && edge_x && edge_z) {
                        continue;
                    }
                    let edges = if red {
                        let inner = radius - 2;
                        [x < -inner, x > inner, z < -inner, z > inner]
                    } else {
                        // Expose the two sides adjacent to each missing corner.
                        let x_limit = radius - i32::from(edge_z);
                        let z_limit = radius - i32::from(edge_x);
                        [x <= -x_limit, x >= x_limit, z <= -z_limit, z >= z_limit]
                    };
                    let faces = [y >= -1, edges[0], edges[1], edges[2], edges[3]];
                    let mut id = source;
                    for (key, shown) in ["up", "west", "east", "north", "south"]
                        .into_iter()
                        .zip(faces)
                    {
                        id = replace(blocks, id, key, if shown { "true" } else { "false" })?;
                    }
                    cap.push(([x, y, z], id));
                }
            }
        }
        Ok(Self {
            red,
            radius,
            stem: state(blocks, &raw["stem_provider"])?,
            cap,
        })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn mushroom(&mut self, mushroom: &Mushroom, origin: Pos) -> Result<bool, Error> {
        let mut height = 4 + self.random.next_int_bound(3)?;
        if self.random.next_int_bound(12)? == 0 {
            height *= 2;
        }
        let [x, y, z] = origin;
        if y < -63
            || y + height + 1 > 319
            || !self.read(up(origin, -1))?.mushroom_floor(mushroom.red)
        {
            return Ok(false);
        }
        for dy in 0..=height {
            // The game supplies -1 as the nominal height for this radius
            // query. The red mushroom therefore screens only its stem.
            let r = if !mushroom.red && dy > 3 {
                mushroom.radius
            } else {
                0
            };
            for dx in -r..=r {
                for dz in -r..=r {
                    let block = self.read([x + dx, y + dy, z + dz])?;
                    if !block.air() && !block.leaf() {
                        return Ok(false);
                    }
                }
            }
        }
        for &([dx, dy, dz], state) in &mushroom.cap {
            self.mushroom_block([x + dx, y + height + dy, z + dz], state)?;
        }
        for dy in 0..height {
            self.mushroom_block(up(origin, dy), mushroom.stem)?;
        }
        Ok(true)
    }

    fn mushroom_block(&mut self, at: Pos, id: StateId) -> Result<(), Error> {
        if self.read(at)?.mushroom_space() {
            self.world.set_tree_block(at, id, 3)?;
        }
        Ok(())
    }
}
