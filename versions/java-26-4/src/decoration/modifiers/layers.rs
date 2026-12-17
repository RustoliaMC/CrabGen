//! Nether-specific placement providers and the floor scan used by
//! `count_on_every_layer`. All floor positions are collected before visiting
//! the rest of a placement chain, preserving draw order and initial heights.

use super::{
    BlockRegistry, Chain, Count, DataPack, Decoration, Error, Full, Height, HeightKind,
    HeightSource, Kind, Modifier, Modifiers, PlacementContext, Random, RandomSource, StateId,
    States, Temperature, Traversal, Value, integer, states,
};
use std::collections::BTreeMap;

impl Modifiers {
    pub(crate) fn nether(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let schedule = Decoration::nether(data)?;
        let mut chains = BTreeMap::new();
        for slot in schedule.slots.iter().filter(|s| s.kind == Kind::Feature) {
            let raw = data.worldgen("placed_feature", &slot.id)?;
            chains.insert(slot.id.clone(), chain(&raw, blocks, slot.biomes)?);
        }
        Ok(Self {
            schedule,
            chains,
            full: Some(Box::new(Full {
                noise: Temperature::new()?,
                states: States::load(data, blocks)?,
            })),
        })
    }
}

fn chain(raw: &Value, blocks: &BlockRegistry, biomes: u64) -> Result<Chain, Error> {
    let feature = raw["feature"]
        .as_str()
        .ok_or(Error::Field("Nether feature"))?
        .to_owned();
    let mut list = raw["placement"]
        .as_array()
        .filter(|v| v.len() <= 11)
        .ok_or(Error::Field("Nether placement"))?
        .as_slice();
    let layers = if let Some((first, rest)) = list.split_first()
        && first["type"] == "minecraft:count_on_every_layer"
    {
        let count = integer(&first["count"])?;
        if !(1..=40).contains(&count) {
            return Err(Error::Field("layer count"));
        }
        list = rest;
        let bedrock = blocks
            .default_state("bedrock")
            .ok_or(Error::Field("bedrock"))?;
        Some(Layers { count, bedrock })
    } else {
        None
    };
    let mut steps = Vec::with_capacity(list.len());
    let mut attempts = 1_i32;
    for item in list {
        let m = match item["type"].as_str() {
            Some("minecraft:height_range") => {
                Modifier::HeightRange(Height::parse_in(&item["height"], [0, 127])?)
            }
            Some("minecraft:count") => {
                let count = Count::nether(&item["count"])?;
                attempts = attempts
                    .checked_mul(count.max())
                    .filter(|v| *v <= 4096)
                    .ok_or(Error::Field("Nether placement count product"))?;
                Modifier::Count(count)
            }
            _ => Modifier::parse(item, Some(blocks))?,
        };
        steps.push(m);
    }
    Ok(Chain {
        feature,
        biomes,
        modifiers: Ok(steps),
        min_y: 0,
        layers,
    })
}

#[derive(Debug)]
pub(super) struct Layers {
    count: i32,
    bedrock: StateId,
}

impl Layers {
    pub(super) fn positions(
        &self,
        state: &Traversal<'_, impl PlacementContext>,
        [x0, z0]: [i32; 2],
        random: &mut Random,
    ) -> Result<Vec<[i32; 3]>, Error> {
        let mut output = Vec::new();
        for layer in 0..=256 {
            let before = output.len();
            for _ in 0..self.count {
                let x = x0 + random.next_int_bound(16)?;
                let z = z0 + random.next_int_bound(16)?;
                let top = state.height(HeightSource::Live(HeightKind::MotionBlocking), [x, z])?;
                if let Some(y) = self.floor(state, x, z, top, layer)? {
                    output.push([x, y, z]);
                }
            }
            if output.len() == before {
                break;
            }
        }
        Ok(output)
    }

    fn floor(
        &self,
        state: &Traversal<'_, impl PlacementContext>,
        x: i32,
        z: i32,
        top: i32,
        layer: i32,
    ) -> Result<Option<i32>, Error> {
        let states = &state.full()?.states;
        let sample = |y| {
            let at = [x, y, z];
            let id = state.context.block(at).ok_or(Error::MissingBlock(at))?;
            states.get(id)
        };
        let empty = states::AIR | states::WATER | states::LAVA;
        let mut open = sample(top)?.has(empty);
        let mut seen = 0;
        for y in (1..=top).rev() {
            let state = sample(y - 1)?;
            if open && !state.has(empty) && state.default != self.bedrock {
                if seen == layer {
                    return Ok(Some(y));
                }
                seen += 1;
            }
            open = state.has(empty);
        }
        Ok(None)
    }
}
