//! Center the normal Overworld sulfur spring templates and apply their
//! immediate effects to the current feature neighborhood.

use super::{Error, Window};
use crate::{
    branches::Branches,
    deposits::{DepositWorld, Fluid},
    feature_values::Weighted,
    simple_blocks::SimpleWorld,
    template_blocks::{self, Effect, Prepared},
    templates::{Rotation, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct Springs {
    groups: BTreeMap<String, Weighted<usize>>,
    templates: Vec<Prepared>,
}

impl Springs {
    pub(super) fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        graph: &Branches,
    ) -> Result<Self, Error> {
        let mut groups = BTreeMap::new();
        let mut ids = Vec::new();
        for leaf in graph.terminals().filter(|leaf| {
            leaf.kind == "minecraft:template" && leaf.id.starts_with("minecraft:sulfur_spring#")
        }) {
            if leaf.definition.get("processors").is_some() {
                return Err(template_blocks::Error::Processor(leaf.id.into()).into());
            }
            let entries =
                Weighted::parse(&leaf.definition["templates"], Error::Registry, |item| {
                    if item.get("rotations").is_some() {
                        return Err(Error::Registry("spring rotations"));
                    }
                    let name = item["id"]
                        .as_str()
                        .filter(|id| id.starts_with("minecraft:spring/sulfur_spring_"))
                        .ok_or(Error::Registry("spring template"))?;
                    let index = ids.len();
                    ids.push(name.to_owned());
                    Ok(index)
                })?;
            groups.insert(leaf.id.to_owned(), entries);
        }
        if ids.len() != 10 || groups.len() != 4 {
            return Err(Error::Registry("sulfur spring template catalog"));
        }
        let names = ids.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(Self {
            groups,
            templates: Prepared::load_many(data, blocks, &names)?,
        })
    }

    pub(super) fn supports(&self, id: &str) -> bool {
        self.groups.contains_key(id)
    }

    pub(super) fn place(
        &self,
        world: &mut Window<'_>,
        id: &str,
        at: [i32; 3],
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<bool, Error> {
        let group = self.groups.get(id).ok_or_else(|| Error::Leaf(id.into()))?;
        let index = *group.sample(random).map_err(template_blocks::Error::from)?;
        let template = self
            .templates
            .get(index)
            .ok_or(Error::Registry("spring template index"))?;
        let rotation = match random
            .next_int_bound(4)
            .map_err(template_blocks::Error::from)?
        {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        };
        let origin = centered(at, rotation, template.size())?;
        Ok(
            template.place_feature(world, origin, rotation, random, |world, effect| {
                apply(world, &effect)
            })?,
        )
    }
}

fn centered(
    at: [i32; 3],
    rotation: Rotation,
    [width, _, depth]: [i32; 3],
) -> Result<[i32; 3], template_blocks::Error> {
    // Java rotates the two negative axis vectors separately. With no
    // mirror and a zero pivot this is their transformed sum.
    let transform = Transform {
        origin: at,
        rotation,
        ..Transform::default()
    };
    Ok(transform.block([-(width / 2), 0, -(depth / 2)])?)
}

pub(super) fn apply(world: &mut Window<'_>, effect: &Effect) -> Result<(), template_blocks::Error> {
    use template_blocks::Error as Failure;
    match *effect {
        Effect::FluidTick { at, state, delay } => {
            let fluid = match world
                .features
                .source
                .blocks()
                .state(state)
                .map(crabgen_data::blocks::BlockState::name)
            {
                Some("minecraft:water") => Fluid::Water,
                Some("minecraft:lava") => Fluid::Lava,
                _ => return Err(Failure::Effect(at)),
            };
            world
                .schedule_fluid_tick(at, fluid, delay)
                .map_err(|_| Failure::Effect(at))
        }
        Effect::BlockTick { at, state, delay } => world
            .schedule_block_tick(at, state, delay)
            .map_err(|_| Failure::Effect(at)),
        // WorldGenRegion has no running neighbor simulation. The template
        // already applied its shape pass and posted any explicit ticks.
        Effect::Neighbors { .. } => Ok(()),
        _ => Err(Failure::Field("unexpected template effect")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_width_and_odd_depth_use_local_negative_axes() {
        let size = [8, 11, 9];
        for (rotation, expected) in [
            (Rotation::None, [-20, -6, 11]),
            (Rotation::Clockwise90, [-12, -6, 11]),
            (Rotation::Clockwise180, [-12, -6, 19]),
            (Rotation::Counterclockwise90, [-20, -6, 19]),
        ] {
            assert_eq!(centered([-16, -6, 15], rotation, size).unwrap(), expected);
        }
    }
}
