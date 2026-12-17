//! Test connector pairs, reserve accepted space and link both endpoints.

use super::{
    Builder, Connector, Element, Error, Location, Pending, Piece, Pos, Reverse, TURNS, bounds,
    moved, shuffle,
};
use crabgen_nbt::{Compound, Tag};

impl<'a> Builder<'a> {
    pub(super) fn attach(
        &mut self,
        index: usize,
        space: usize,
        depth: i32,
        from: Connector<'a>,
        element: &'a Element,
    ) -> Result<bool, Error> {
        let parent = self.pieces[index].location;
        let mut turns = TURNS;
        shuffle(&mut self.random, &mut turns)?;
        for rotation in turns {
            let joints = element.connectors([0; 3], rotation, &mut self.random)?;
            let area = bounds(element, [0; 3], rotation)?;
            let extra = self.expansion(area, &joints)?;
            for to in joints {
                if !from.accepts(to) {
                    continue;
                }
                let exit = from.exit();
                let mut origin: Pos = std::array::from_fn(|i| exit[i] - to.position[i]);
                let a = from.position[1] - parent.bounds.min[1];
                let b = to.position[1];
                let delta = a - b + from.front[1];
                let (bottom, source_y) = if parent.element.rigid && element.rigid {
                    (parent.bounds.min[1] + delta, from.position[1])
                } else {
                    let y = self.surface(from.position[0], from.position[2])?;
                    let joint_y = if parent.element.rigid {
                        from.position[1]
                    } else if element.rigid {
                        y
                    } else {
                        y + delta / 2
                    };
                    (y - b, joint_y)
                };
                origin[1] = bottom - area.min[1];
                let mut bounds = moved(area, origin);
                if extra > 0 {
                    bounds.max[1] = bounds.max[1].max(bottom + extra + 1);
                }
                if !self.spaces[space].fits(bounds) {
                    continue;
                }
                self.spaces[space].occupied.push(bounds);
                let ground = if element.rigid {
                    parent.ground - delta
                } else {
                    1
                };
                let child = Location {
                    element,
                    origin,
                    rotation,
                    bounds,
                    ground,
                };
                self.pieces[index].junctions.push(junction(
                    exit,
                    source_y - a + parent.ground,
                    delta,
                    element.rigid,
                ));
                let back = junction(
                    from.position,
                    source_y - b + ground,
                    -delta,
                    parent.element.rigid,
                );
                let child_index = self.pieces.len();
                self.pieces.push(Piece {
                    location: child,
                    junctions: vec![back],
                });
                if depth < self.rule.depth {
                    self.pending.push(Pending {
                        priority: from.joint.placement,
                        index: Reverse(child_index),
                        space,
                        depth: depth + 1,
                    });
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn junction([x, _, z]: Pos, y: i32, delta: i32, rigid: bool) -> Tag {
    let projection = if rigid { "rigid" } else { "terrain_matching" };
    Tag::Compound(Compound::from([
        ("source_x".into(), Tag::Int(x)),
        ("source_ground_y".into(), Tag::Int(y)),
        ("source_z".into(), Tag::Int(z)),
        ("delta_y".into(), Tag::Int(delta)),
        ("dest_proj".into(), Tag::String(projection.into())),
    ]))
}
