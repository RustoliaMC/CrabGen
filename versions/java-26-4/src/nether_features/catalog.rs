//! Profile-specific block roles and configured terminal parameters.

use super::{
    BTreeMap, DataPack, Error, Random, RandomSource, StateId, blocks::BlockRegistry, heightmaps,
};
use crate::decoration::states;
use serde_json::Value;

pub(super) const AIR: u16 = 1;
pub(super) const MUSHROOM: u16 = 1 << 1;
pub(super) const ROOTS: u16 = 1 << 2;
pub(super) const FUNGUS: u16 = 1 << 3;
pub(super) const SPROUT: u16 = 1 << 4;
pub(super) const BARRIER: u16 = 1 << 5;
pub(super) const DELTA_PROTECTED: u16 = 1 << 6;
pub(super) const REPLACEABLE: u16 = 1 << 7;
pub(super) const STEM_REPLACEABLE: u16 = 1 << 8;
pub(super) const LAVA: u16 = 1 << 9;

#[derive(Debug)]
pub(super) struct Catalog {
    roles: Box<[u16]>,
    pub air: StateId,
    pub lava: StateId,
    pub rock: StateId,
    pub basalt: StateId,
    pub blackstone: StateId,
    pub magma: StateId,
    pub glowstone: StateId,
    pub forest: [Forest; 2],
    pub luminous: StateId,
    pub twisting: Vine,
    pub weeping: Vine,
    pub springs: BTreeMap<String, Spring>,
    pub simple: BTreeMap<String, Plant>,
}

#[derive(Debug)]
pub(super) struct Forest {
    pub floor: StateId,
    pub stem: StateId,
    pub hat: StateId,
}

#[derive(Debug)]
pub(super) struct Vine {
    pub body: StateId,
    pub tips: Vec<StateId>,
}

#[derive(Debug)]
pub(super) struct Spring {
    pub below: bool,
    pub rocks: u8,
    pub holes: u8,
    pub valid: Vec<StateId>,
}

#[derive(Debug)]
pub(super) struct Plant {
    entries: Vec<(StateId, u16, i32)>,
    total: i32,
}

fn id(blocks: &BlockRegistry, name: &str) -> Result<StateId, Error> {
    blocks.default_state(name).ok_or(Error::Field("block"))
}

fn list(value: &Value, blocks: &BlockRegistry) -> Result<Vec<StateId>, Error> {
    if let Some(name) = value.as_str() {
        return Ok(vec![id(blocks, name)?]);
    }
    value
        .as_array()
        .ok_or(Error::Field("block list"))?
        .iter()
        .map(|v| id(blocks, v.as_str().ok_or(Error::Field("block name"))?))
        .collect()
}

impl Vine {
    fn load(blocks: &BlockRegistry, name: &str) -> Result<Self, Error> {
        let mut tips = Vec::new();
        for age in 17..=25 {
            let value = age.to_string();
            tips.push(blocks.state_id(name, [("age", value.as_str())])?);
        }
        Ok(Self {
            body: id(blocks, &format!("{name}_plant"))?,
            tips,
        })
    }
}

impl Forest {
    fn load(data: &DataPack, blocks: &BlockRegistry, key: &str) -> Result<Self, Error> {
        let raw = data.worldgen("feature", key)?;
        let state =
            |field: &'static str| id(blocks, raw[field].as_str().ok_or(Error::Field(field))?);
        Ok(Self {
            floor: state("valid_base_block")?,
            stem: state("stem_state")?,
            hat: state("hat_state")?,
        })
    }
}

impl Catalog {
    pub(super) fn has(&self, id: StateId, role: u16) -> bool {
        self.roles[usize::from(id.get())] & role != 0
    }

    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut springs = BTreeMap::new();
        for key in [
            "spring_lava_nether",
            "spring_lava_overworld",
            "spring_nether_closed",
            "spring_nether_open",
        ] {
            let raw = data.worldgen("feature", key)?;
            let count = |field: &'static str, default: u8| {
                raw.get(field)
                    .map_or(Some(default), |v| {
                        v.as_u64().and_then(|n| u8::try_from(n).ok())
                    })
                    .ok_or(Error::Field(field))
            };
            if raw["state"]["id"] != "minecraft:lava" {
                return Err(Error::Field("spring lava"));
            }
            springs.insert(
                format!("minecraft:{key}"),
                Spring {
                    below: raw
                        .get("requires_block_below")
                        .map_or(Some(true), Value::as_bool)
                        .ok_or(Error::Field("spring below"))?,
                    rocks: count("rock_count", 4)?,
                    holes: count("hole_count", 1)?,
                    valid: list(&raw["valid_blocks"], blocks)?,
                },
            );
        }
        let mut simple = BTreeMap::new();
        for key in [
            "brown_mushroom",
            "red_mushroom",
            "crimson_forest_vegetation",
            "warped_forest_vegetation",
            "crimson_roots",
            "nether_sprouts",
            "patch_fire",
            "patch_soul_fire",
        ] {
            let raw = data.worldgen("feature", key)?;
            simple.insert(
                format!("minecraft:{key}"),
                Plant::parse(&raw["to_place"], blocks)?,
            );
        }
        Ok(Self {
            roles: roles(data, blocks)?,
            air: id(blocks, "air")?,
            lava: id(blocks, "lava")?,
            rock: id(blocks, "netherrack")?,
            basalt: id(blocks, "basalt")?,
            blackstone: id(blocks, "blackstone")?,
            magma: id(blocks, "magma_block")?,
            glowstone: id(blocks, "glowstone")?,
            forest: [
                Forest::load(data, blocks, "crimson_fungus")?,
                Forest::load(data, blocks, "warped_fungus")?,
            ],
            luminous: id(blocks, "shroomlight")?,
            twisting: Vine::load(blocks, "twisting_vines")?,
            weeping: Vine::load(blocks, "weeping_vines")?,
            springs,
            simple,
        })
    }
}

fn roles(data: &DataPack, blocks: &BlockRegistry) -> Result<Box<[u16]>, Error> {
    let info = states::States::load(data, blocks)?;
    let roles = [
        ("supports_warped_roots", ROOTS),
        ("supports_warped_fungus", FUNGUS),
        ("supports_nether_sprouts", SPROUT),
        ("cannot_place_basalt_pillar_on", BARRIER),
    ];
    let tags = roles
        .into_iter()
        .map(|(name, flag)| heightmaps::tag(data, blocks, name).map(|names| (names, flag)))
        .collect::<Result<Vec<_>, _>>()?;
    let raw = data.worldgen("feature", "crimson_fungus")?;
    let names = list(&raw["replaceable_blocks"]["blocks"], blocks)?;
    let mut result = Vec::with_capacity(blocks.state_count());
    for i in (0..=u16::MAX).take(blocks.state_count()) {
        let state = StateId::new(i);
        let item = info.get(state)?;
        let name = blocks.state(state).ok_or(Error::Field("state"))?.name();
        let mut flags = 0;
        for (names, flag) in &tags {
            if names.contains(name) {
                flags |= flag;
            }
        }
        if item.has(states::AIR) {
            flags |= AIR;
        }
        if item.has(states::UP) {
            flags |= MUSHROOM;
        }
        if item.has(states::REPLACEABLE) {
            flags |= REPLACEABLE;
        }
        if names.contains(&item.default) {
            flags |= STEM_REPLACEABLE;
        }
        if name == "minecraft:lava" {
            flags |= LAVA;
        }
        if matches!(
            name,
            "minecraft:bedrock"
                | "minecraft:nether_bricks"
                | "minecraft:nether_brick_fence"
                | "minecraft:nether_brick_stairs"
                | "minecraft:nether_wart"
                | "minecraft:chest"
                | "minecraft:spawner"
        ) {
            flags |= DELTA_PROTECTED;
        }
        result.push(flags);
    }
    Ok(result.into_boxed_slice())
}

impl Plant {
    fn parse(raw: &Value, blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut entries = Vec::new();
        let mut total = 0_i32;
        let mut add = |name: &str, weight: i32| -> Result<(), Error> {
            let support = match name {
                "minecraft:crimson_roots" | "minecraft:warped_roots" => ROOTS,
                "minecraft:crimson_fungus" | "minecraft:warped_fungus" => FUNGUS,
                "minecraft:nether_sprouts" => SPROUT,
                "minecraft:red_mushroom" | "minecraft:brown_mushroom" => MUSHROOM,
                "minecraft:fire" | "minecraft:soul_fire" => 0,
                _ => return Err(Error::Field("plant support")),
            };
            total = total
                .checked_add(weight)
                .ok_or(Error::Field("plant weight"))?;
            entries.push((id(blocks, name)?, support, total));
            Ok(())
        };
        if let Some(name) = raw["id"].as_str() {
            add(name, 1)?;
        } else {
            for row in raw["entries"]
                .as_array()
                .ok_or(Error::Field("plant entries"))?
            {
                let weight = row["weight"]
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .filter(|v| *v > 0)
                    .ok_or(Error::Field("weight"))?;
                add(
                    row["data"].as_str().ok_or(Error::Field("weighted plant"))?,
                    weight,
                )?;
            }
        }
        if entries.is_empty() {
            return Err(Error::Field("plant entries"));
        }
        Ok(Self { entries, total })
    }

    pub(super) fn choose(&self, random: &mut Random) -> Result<(StateId, u16), Error> {
        let n = if self.entries.len() == 1 {
            0
        } else {
            random.next_int_bound(self.total)?
        };
        self.entries
            .iter()
            .find_map(|&(id, support, limit)| (n < limit).then_some((id, support)))
            .ok_or(Error::Field("plant choice"))
    }
}
