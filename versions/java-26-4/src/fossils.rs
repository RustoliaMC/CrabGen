//! Normal Overworld fossil placement in Java 26.4.
//!
//! Dispatch each configured fossil terminal with the counted decoration
//! stream already advanced by the outer placement chain.

mod load;
#[cfg(test)]
mod tests;

pub use crate::template_blocks::{Effect, Error};
use crate::{
    decoration::{self, HeightSource, states},
    ores::OreWorld,
    template_blocks::{Info, PaletteSource, Prepared, Processor, Settings},
    templates::{Bounds, Rotation, Transform},
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeSet;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

const COAL: &str = "minecraft:fossil_coal";
const DIAMONDS: &str = "minecraft:fossil_diamonds";

/// Reusable template pairs and replacement rules for one prepared registry.
#[derive(Debug)]
pub struct Fossils {
    pairs: Vec<Pair>,
    protected: BTreeSet<StateId>,
    diamond: StateId,
    liquids: [StateId; 2],
}

#[derive(Debug)]
struct Pair {
    bone: Prepared,
    ore: Prepared,
}

impl Fossils {
    /// Whether this configured feature ID selects the vanilla fossil algorithm.
    #[must_use]
    pub fn supports(id: &str) -> bool {
        matches!(id, COAL | DIAMONDS)
    }

    /// Apply the fossil and its overlay. Request live writes, shape changes
    /// and neighbor ticks in order. A rejected fossil returns false.
    ///
    /// # Errors
    ///
    /// Stops at the first invalid identifier or coordinate, unavailable
    /// context, failed block write or effect. Discard failed generation.
    pub fn place_with<W: OreWorld>(
        &self,
        world: &mut W,
        id: &str,
        at: Pos,
        random: &mut Random,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let replacement = match id {
            COAL => None,
            DIAMONDS => Some(self.diamond),
            _ => return Err(Error::Field("fossil terminal")),
        };
        let [x, y, z] = at;
        if !(-64..=319).contains(&y)
            || [x, z]
                .iter()
                .any(|v| !(-30_000_000..30_000_000).contains(v))
        {
            return Err(Error::Field("fossil origin"));
        }
        let rotation = match random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        };
        let index =
            usize::try_from(random.next_int_bound(8)?).map_err(|_| Error::Field("fossil index"))?;
        let pair = self.pairs.get(index).ok_or(Error::Field("fossil index"))?;
        let transform = align(world, at, pair.bone.size(), rotation, random)?;
        if empty_corners(
            world,
            &pair.bone,
            self.liquids,
            transform.bounds(pair.bone.size())?,
        )? > 4
        {
            return Ok(false);
        }
        let settings = Settings {
            transform,
            // Both templates are entirely within the three-chunk clip and
            // have one palette. Consume its draw explicitly before block rot.
            clip: None,
            palette: PaletteSource::Origin,
            waterlogging: true,
            ignore_entities: false,
            known_shape: false,
        };
        for (template, integrity, ore) in [(&pair.bone, 0.9, None), (&pair.ore, 0.1, replacement)] {
            random.next_int_bound(1)?;
            // The processor makes exactly one unconditional draw per entry
            // before world writes. No clipping, entities or other random
            // processors intervene. Keep the two templates' rolls separate.
            let mask = template
                .template()
                .blocks()
                .iter()
                .map(|_| random.next_float() <= integrity)
                .collect::<Vec<_>>();
            let mut processor = Filter {
                template,
                keep: mask.into_iter(),
                ore,
                protected: &self.protected,
            };
            template.place(world, settings, random, &mut [&mut processor], &mut sink)?;
        }
        Ok(true)
    }
}

fn align(
    world: &impl OreWorld,
    [x, y, z]: Pos,
    size: Pos,
    rotation: Rotation,
    random: &mut Random,
) -> Result<Transform, Error> {
    let mut transform = Transform {
        rotation,
        ..Transform::default()
    };
    let bounds = transform.bounds(size)?;
    let width = bounds.max[0] - bounds.min[0] + 1;
    let depth = bounds.max[2] - bounds.min[2] + 1;
    let left = x - width / 2;
    let front = z - depth / 2;
    let mut lowest = y;
    for dx in 0..width {
        for dz in 0..depth {
            let column = [left + dx, front + dz];
            let source = HeightSource::OceanFloorWg;
            let h = world
                .height(source, column)
                .ok_or(decoration::Error::MissingHeight(source, column))?;
            if !(-64..=320).contains(&h) {
                return Err(Error::Field("fossil height"));
            }
            lowest = lowest.min(h);
        }
    }
    let base = (lowest - 15 - random.next_int_bound(10)?).max(-54);
    transform.origin = [left - bounds.min[0], base, front - bounds.min[2]];
    Ok(transform)
}

fn empty_corners(
    world: &impl OreWorld,
    template: &Prepared,
    liquids: [StateId; 2],
    bounds: Bounds,
) -> Result<usize, Error> {
    let mut count = 0;
    for x in [bounds.min[0], bounds.max[0]] {
        for y in [bounds.min[1], bounds.max[1]] {
            for z in [bounds.min[2], bounds.max[2]] {
                let at = [x, y, z];
                let state = world.block(at).ok_or(decoration::Error::MissingBlock(at))?;
                let properties = template.state_info(state)?;
                count += usize::from(
                    properties.has(states::AIR) || liquids.contains(&properties.default),
                );
            }
        }
    }
    Ok(count)
}

struct Filter<'a> {
    template: &'a Prepared,
    keep: std::vec::IntoIter<bool>,
    ore: Option<StateId>,
    protected: &'a BTreeSet<StateId>,
}

impl<W: OreWorld> Processor<W> for Filter<'_> {
    fn process(
        &mut self,
        world: &W,
        _: &Settings,
        _: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        if !self.keep.next().ok_or(Error::Field("fossil rot"))? {
            return Ok(false);
        }
        if let Some(ore) = self.ore {
            current.state = ore;
        }
        let state = world
            .block(current.at)
            .ok_or(decoration::Error::MissingBlock(current.at))?;
        Ok(!self
            .protected
            .contains(&self.template.state_info(state)?.default))
    }
}
