//! Terminal features that do not require a separate growth pass.
use super::{
    Compound, Error, Features, OreWorld, Pos, Random, RandomSource, StateId, Tag, Window,
    heightmaps,
};
use crate::decoration::PlacementContext;
use crabgen_data::{DataPack, blocks::BlockRegistry};

#[derive(Debug)]
pub(super) struct Palette {
    pub air: StateId,
    pub void: StateId,
    pub stone: StateId,
    pub obsidian: StateId,
    pub bedrock: StateId,
    pub fire: StateId,
    pub gateway: StateId,
    pub bars: [StateId; 16],
    pub stem: [StateId; 64],
    pub flower: StateId,
}

impl Palette {
    pub(super) fn new(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        for (id, expected) in [
            (
                "end_spike",
                serde_json::json!({"type":"minecraft:end_spike","spikes":[]}),
            ),
            (
                "end_platform",
                serde_json::json!({"type":"minecraft:end_platform"}),
            ),
            (
                "end_island",
                serde_json::json!({"type":"minecraft:end_island"}),
            ),
            (
                "end_gateway_return",
                serde_json::json!({"type":"minecraft:end_gateway","exact":true,"exit":[100,50,0]}),
            ),
            (
                "chorus_plant",
                serde_json::json!({"type":"minecraft:chorus_plant"}),
            ),
        ] {
            if data.worldgen("feature", id)? != expected {
                return Err(Error::Field(id));
            }
        }
        let supports = heightmaps::tag(data, blocks, "supports_chorus_plant")?;
        if supports.len() != 1 || !supports.contains("minecraft:end_stone") {
            return Err(Error::Field("supports_chorus_plant"));
        }
        let state = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let air = state("air")?;
        let mut bars = [air; 16];
        let mut stem = [air; 64];
        let horizontal = ["north", "east", "south", "west"];
        let all = ["north", "east", "south", "west", "down", "up"];
        for (mask, value) in bars.iter_mut().enumerate() {
            let properties = connections(mask, &horizontal).chain([("waterlogged", "false")]);
            *value = blocks.state_id("iron_bars", properties)?;
        }
        for (mask, value) in stem.iter_mut().enumerate() {
            *value = blocks.state_id("chorus_plant", connections(mask, &all))?;
        }
        Ok(Self {
            air,
            bars,
            stem,
            stone: state("end_stone")?,
            void: state("void_air")?,
            obsidian: state("obsidian")?,
            bedrock: state("bedrock")?,
            gateway: state("end_gateway")?,
            fire: state("fire")?,
            flower: blocks.state_id("chorus_flower", [("age", "5")])?,
        })
    }
}

fn connections<'a>(
    mask: usize,
    axes: &'a [&'static str],
) -> impl Iterator<Item = (&'static str, &'static str)> + 'a {
    axes.iter().enumerate().map(move |(i, &key)| {
        (
            key,
            if mask & (1 << i) == 0 {
                "false"
            } else {
                "true"
            },
        )
    })
}

impl Features<'_> {
    pub(super) fn place(
        &self,
        world: &mut Window<'_>,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        match id {
            "minecraft:end_island" => self.island(world, at, random)?,
            "minecraft:end_platform" => self.platform(world, at)?,
            "minecraft:end_gateway_return" => self.gateway(world, at)?,
            "minecraft:end_spike" => self.spikes(world, at, random)?,
            "minecraft:chorus_plant" => return self.chorus(world, at, random),
            _ => return Err(Error::Field("configured End feature")),
        }
        Ok(true)
    }

    fn island(
        &self,
        world: &mut Window<'_>,
        [x, mut y, z]: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        // Radius changes only in half-block increments. Use doubled integers.
        let mut diameter = 2 * (4 + random.next_int_bound(3)?);
        while diameter > 1 {
            let side = (diameter + 1) / 2;
            for dx in -side..=side {
                for dz in -side..=side {
                    if 4 * (dx * dx + dz * dz) <= (diameter + 2).pow(2) {
                        world.set_block([x + dx, y, z + dz], self.palette.stone)?;
                    }
                }
            }
            diameter -= 1 + 2 * random.next_int_bound(2)?;
            y -= 1;
        }
        Ok(())
    }

    fn platform(&self, world: &mut Window<'_>, [x, y, z]: Pos) -> Result<(), Error> {
        for dz in -2..=2 {
            for dx in -2..=2 {
                for dy in -1..3 {
                    let state = if dy == -1 {
                        self.palette.obsidian
                    } else {
                        self.palette.air
                    };
                    let at = [x + dx, y + dy, z + dz];
                    if world.block(at) != Some(state) {
                        world.set_block(at, state)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn gateway(&self, world: &mut Window<'_>, [x, y, z]: Pos) -> Result<(), Error> {
        for dz in -1..=1 {
            for dy in -2_i32..=2 {
                for dx in -1..=1 {
                    let center = dx == 0 && dz == 0;
                    let at = [x + dx, y + dy, z + dz];
                    let state = if center && dy == 0 {
                        self.palette.gateway
                    } else if center || (dy.abs() == 1 && (dx == 0 || dz == 0)) {
                        self.palette.bedrock
                    } else {
                        self.palette.air
                    };
                    world.set_block(at, state)?;
                }
            }
        }
        let payload = Compound::from([
            ("id".into(), Tag::String("minecraft:end_gateway".into())),
            ("x".into(), Tag::Int(x)),
            ("y".into(), Tag::Int(y)),
            ("z".into(), Tag::Int(z)),
            ("components".into(), Tag::Compound(Compound::new())),
            ("Age".into(), Tag::Long(0)),
            ("ExactTeleport".into(), Tag::Byte(1)),
            ("exit_portal".into(), Tag::IntArray(vec![100, 50, 0])),
        ]);
        world.payload([x, y, z], payload)?;
        Ok(())
    }
}
