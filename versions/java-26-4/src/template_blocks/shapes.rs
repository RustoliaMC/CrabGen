//! Liquid preservation, exposed faces and the final neighbor sweep.
//!
//! The supported updates cover spring and igloo materials and the adjacent
//! terrain cases exercised by the stock probes.

use super::{Effect, Error, OreWorld, Placement, Pos, StateId, states};
use std::collections::BTreeSet;

const WEST: Pos = [-1, 0, 0];
const EAST: Pos = [1, 0, 0];
const NORTH: Pos = [0, 0, -1];
const SOUTH: Pos = [0, 0, 1];
const DOWN: Pos = [0, -1, 0];
const UP: Pos = [0, 1, 0];

fn offset(at: Pos, step: Pos) -> Pos {
    std::array::from_fn(|i| at[i] + step[i])
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Placement<'_, W, F> {
    pub(super) fn waterlog(&mut self, at: Pos, logged: StateId) -> Result<(), Error> {
        self.world.set_block(at, logged)?;
        (self.sink)(
            self.world,
            Effect::FluidTick {
                at,
                state: self.template.catalog.water,
                delay: 5,
            },
        )
    }

    pub(super) fn restore_water(
        &mut self,
        sources: &BTreeSet<Pos>,
        mut pending: Vec<Pos>,
    ) -> Result<(), Error> {
        while !pending.is_empty() {
            let mut next = Vec::new();
            for &at in &pending {
                let mut found = None;
                for step in [UP, NORTH, EAST, SOUTH, WEST] {
                    let pos = offset(at, step);
                    let neighbor = self.read(pos)?;
                    if self.source(neighbor)? && !sources.contains(&pos) {
                        found = Some(neighbor);
                        break;
                    }
                }
                let catalog = &self.template.catalog;
                if let Some(source) = found {
                    if catalog.states.get(source)?.has(states::WATER_SOURCE)
                        && let Some(logged) = catalog.neighbor(self.read(at)?)?.logged
                    {
                        self.waterlog(at, logged)?;
                    }
                } else {
                    next.push(at);
                }
            }
            if next.len() == pending.len() {
                break;
            }
            pending = next;
        }
        Ok(())
    }

    pub(super) fn edge_shapes(&mut self, placed: &[(Pos, bool)]) -> Result<(), Error> {
        // Visit solid/non-solid boundaries in each AxisCycle. Sorting the
        // sparse occupied positions avoids a dense allocation for sparse inputs.
        let occupied: BTreeSet<_> = placed.iter().map(|&(at, _)| at).collect();
        let mut points: Vec<_> = occupied.iter().copied().collect();
        for [first, second, axis] in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
            points.sort_unstable_by_key(|p| (p[first], p[second], p[axis]));
            for &at in &points {
                for sign in [-1, 1] {
                    let mut step = [0; 3];
                    step[axis] = sign;
                    let neighbor = offset(at, step);
                    if occupied.contains(&neighbor) {
                        continue;
                    }
                    let inside = self.read(at)?;
                    let outside = self.read(neighbor)?;
                    let updated = self.update(at, inside, step, outside)?;
                    if inside != updated {
                        self.world.set_block(at, updated)?;
                    }
                    step[axis] = -sign;
                    let other = self.update(neighbor, outside, step, updated)?;
                    if outside != other {
                        self.world.set_block(neighbor, other)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn neighbor_shapes(&mut self, at: Pos) -> Result<StateId, Error> {
        let initial = self.read(at)?;
        let mut state = initial;
        for direction in [WEST, EAST, NORTH, SOUTH, DOWN, UP] {
            let other = self.read(offset(at, direction))?;
            state = self.update(at, state, direction, other)?;
        }
        if state != initial {
            self.world.set_block(at, state)?;
        }
        Ok(state)
    }

    fn update(
        &mut self,
        at: Pos,
        state: StateId,
        step: Pos,
        other: StateId,
    ) -> Result<StateId, Error> {
        let catalog = &self.template.catalog;
        let info = catalog.states.get(state)?;
        if info.has(states::LIQUID) && (self.source(state)? || self.source(other)?) {
            let delay = if info.default == catalog.lava { 30 } else { 5 };
            (self.sink)(
                self.world,
                Effect::FluidTick {
                    at,
                    state: info.default,
                    delay,
                },
            )?;
        }
        if step == UP
            && let Some(variants) = catalog.snowy.get(&info.default)
        {
            let snow = catalog.snow.contains(&catalog.states.get(other)?.default);
            return Ok(variants[usize::from(snow)]);
        }
        if info.default == catalog.spike {
            return self.spike(at, state, step);
        }
        if info.default == catalog.potent {
            let above = self.read(offset(at, UP))?;
            let below = self.read(offset(at, DOWN))?;
            let variant = if !catalog.states.get(above)?.has(states::WATER_SOURCE) {
                0
            } else if below == catalog.lava {
                1
            } else if below == catalog.magma {
                2
            } else {
                3
            };
            return Ok(catalog.geyser[variant]);
        }
        self.marine_shape(at, state, step, other)
    }

    fn spike(&mut self, at: Pos, state: StateId, step: Pos) -> Result<StateId, Error> {
        let catalog = &self.template.catalog;
        let spike = catalog
            .spikes
            .get(&state)
            .ok_or(Error::Field("spike state"))?;
        if state == spike.logged {
            (self.sink)(
                self.world,
                Effect::FluidTick {
                    at,
                    state: catalog.water,
                    delay: 5,
                },
            )?;
        }
        if step[1] == 0 {
            return Ok(state);
        }
        let (tip, base, face, delay) = if spike.up {
            (UP, DOWN, states::UP, 1)
        } else {
            (DOWN, UP, states::DOWN, 2)
        };
        let behind = self.read(offset(at, base))?;
        let connected = catalog
            .spikes
            .get(&behind)
            .is_some_and(|b| b.up == spike.up);
        if step == base && !connected && !catalog.states.get(behind)?.has(face) {
            (self.sink)(
                self.world,
                Effect::BlockTick {
                    at,
                    state: catalog.spike,
                    delay,
                },
            )?;
            return Ok(state);
        }
        let ahead = catalog.spikes.get(&self.read(offset(at, tip))?);
        let shape = match ahead {
            None => 0,
            Some(next) if next.up != spike.up => usize::from(spike.merged || next.merged),
            Some(next) if next.tip => 2,
            Some(_) if connected => 4,
            Some(_) => 3,
        };
        Ok(spike.variants[shape])
    }
}
