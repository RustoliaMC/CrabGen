//! Generation points and the priority queue of attached pool elements.

mod attach;
mod nbt;

use super::{
    Bounds, Catalog, Error, Pos, Random, Rotation, Rule, Transform,
    catalog::{Connector, Element, Pool},
    draw, shuffle, validate,
};
use crate::{
    beardifier::{Adjustment, Inputs, InvalidBox},
    random::LegacyRandom,
};
use crabgen_nbt::Compound;
use std::sync::Arc;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

const TURNS: [Rotation; 4] = [
    Rotation::None,
    Rotation::Clockwise90,
    Rotation::Clockwise180,
    Rotation::Counterclockwise90,
];

#[derive(Clone, Copy)]
struct Location<'a> {
    element: &'a Element,
    origin: Pos,
    rotation: Rotation,
    bounds: Bounds,
    ground: i32,
}

struct Piece<'a> {
    location: Location<'a>,
    junctions: Vec<Junction>,
}

#[derive(Debug)]
struct Junction {
    source: Pos,
    delta: i32,
    rigid: bool,
}

#[derive(Debug)]
struct Child {
    bounds: Bounds,
    origin: Pos,
    ground: i32,
    rotation: Rotation,
    element: Arc<Compound>,
    rigid: bool,
    junctions: Vec<Junction>,
}

/// An accepted layout with ordered child geometry and optional NBT output.
#[derive(Debug)]
pub struct Layout {
    point: Pos,
    bounds: Bounds,
    children: Vec<Child>,
    dry: bool,
}

impl Layout {
    /// Absolute block position used to select the start biome.
    #[must_use]
    pub fn point(&self) -> Pos {
        self.point
    }

    /// Inclusive structure bounds with terrain-adjustment inflation applied.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Append intersecting pieces and junctions in their acceptance order.
    /// Call this once per linked start, using the reference order.
    ///
    /// # Errors
    /// Returns an error if a child has inverted bounds.
    pub fn contribute(
        &self,
        inputs: &mut Inputs,
        adjustment: Adjustment,
    ) -> Result<(), InvalidBox> {
        for child in &self.children {
            let Some(mut selected) = inputs.piece(child.bounds.min, child.bounds.max)? else {
                continue;
            };
            if child.rigid {
                selected.rigid(adjustment, child.ground);
            }
            for joint in &child.junctions {
                selected.junction(joint.source);
            }
        }
        Ok(())
    }
}

struct Space {
    limit: Bounds,
    occupied: Vec<Bounds>,
}

impl Space {
    // All template boxes are integral and axis-aligned. Testing inclusion
    // and overlap on inclusive blocks gives the same result as testing a
    // quarter-block-inset child against the remaining voxel shape.
    fn fits(&self, candidate: Bounds) -> bool {
        contains(self.limit, candidate.min)
            && contains(self.limit, candidate.max)
            && !self.occupied.iter().any(|other| {
                (0..3).all(|i| other.min[i] <= candidate.max[i] && other.max[i] >= candidate.min[i])
            })
    }
}

fn contains(bounds: Bounds, point: Pos) -> bool {
    (0..3).all(|i| (bounds.min[i]..=bounds.max[i]).contains(&point[i]))
}

fn moved(bounds: Bounds, offset: Pos) -> Bounds {
    Bounds {
        min: std::array::from_fn(|i| bounds.min[i] + offset[i]),
        max: std::array::from_fn(|i| bounds.max[i] + offset[i]),
    }
}

fn bounds(element: &Element, origin: Pos, rotation: Rotation) -> Result<Bounds, Error> {
    Ok(Transform {
        origin,
        rotation,
        ..Transform::default()
    }
    .bounds(element.size())?)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Pending {
    priority: i32,
    // Ties are visited in insertion order, including new work enqueued
    // while another priority is being processed.
    index: Reverse<usize>,
    space: usize,
    depth: i32,
}

struct Source<'a> {
    seed: i64,
    catalog: &'a super::Catalog,
    dimensions: [i32; 2],
    surface: &'a mut dyn FnMut([i32; 2]) -> Result<i32, Error>,
}

struct Builder<'a> {
    source: Source<'a>,
    rule: &'a Rule,
    random: Random,
    aliases: BTreeMap<&'a str, &'a str>,
    pieces: Vec<Piece<'a>>,
    spaces: Vec<Space>,
    pending: BinaryHeap<Pending>,
    surfaces: BTreeMap<[i32; 2], i32>,
}

impl Catalog {
    /// Build one attempted start using fresh legacy streams. The predicate
    /// receives quart-aligned block positions. Projected pieces request a
    /// surface height in blocks, one above the highest occupied position.
    ///
    /// # Errors
    /// Reports profile mismatches, invalid chunk coordinates, unavailable
    /// pools, invalid draws, failed surface queries or transform overflow.
    pub fn generate(
        &self,
        seed: i64,
        rule: &Rule,
        chunk: [i32; 2],
        mut allowed: impl FnMut(Pos) -> bool,
        mut surface: impl FnMut([i32; 2]) -> Result<i32, Error>,
    ) -> Result<Option<Layout>, Error> {
        validate(chunk)?;
        if self.fingerprint != rule.fingerprint {
            return Err(Error::Profile);
        }
        if !self.family.contains(
            rule.start_pool
                .strip_prefix("minecraft:")
                .unwrap_or(&rule.start_pool),
        ) {
            return Err(Error::Field("start_pool"));
        }
        let source = Source {
            seed,
            catalog: self,
            dimensions: self.family.dimensions(),
            surface: &mut surface,
        };
        assemble(source, rule, chunk, &mut allowed)
    }
}

fn assemble<'a>(
    source: Source<'a>,
    rule: &'a Rule,
    chunk: [i32; 2],
    allowed: &mut impl FnMut(Pos) -> bool,
) -> Result<Option<Layout>, Error> {
    let [min_y, max_y] = source.dimensions;
    let mut random = Random::new(LegacyRandom::new(0));
    random.set_large_feature_seed(source.seed, chunk[0], chunk[1]);
    let base = [chunk[0] * 16, rule.height(&mut random)?, chunk[1] * 16];
    let mut builder = Builder {
        rule,
        random,
        aliases: rule.aliases.resolve(source.seed, base)?,
        source,
        pieces: Vec::new(),
        spaces: Vec::new(),
        pending: BinaryHeap::new(),
        surfaces: BTreeMap::new(),
    };
    let Some((point, root)) = builder.first(base, allowed)? else {
        return Ok(None);
    };
    if !allowed(point.map(|v| v.div_euclid(4) * 4)) {
        return Ok(None);
    }
    let mut limit = Bounds {
        min: point.map(|v| v - rule.limit),
        max: point.map(|v| v + rule.limit),
    };
    limit.min[1] = limit.min[1].max(min_y + rule.padding);
    limit.max[1] = limit.max[1].min(max_y - rule.padding);
    builder.spaces.push(Space {
        limit,
        occupied: vec![root.bounds],
    });
    builder.pieces.push(Piece {
        location: root,
        junctions: Vec::new(),
    });
    builder.expand(0, 0, 0)?;
    while let Some(work) = builder.pending.pop() {
        builder.expand(work.index.0, work.space, work.depth)?;
    }
    Ok(Some(builder.finish(point, root.bounds)))
}

impl<'a> Builder<'a> {
    fn pool(&self, name: &str) -> Result<&'a Pool, Error> {
        self.source
            .catalog
            .pool(self.aliases.get(name).copied().unwrap_or(name))
    }

    fn surface(&mut self, x: i32, z: i32) -> Result<i32, Error> {
        // Many alternatives can share a parent connector or a column.
        // Position-only base heights do not consume layout randomness.
        if let Some(&height) = self.surfaces.get(&[x, z]) {
            return Ok(height);
        }
        let height = (self.source.surface)([x, z])?;
        if !(-64..=320).contains(&height) {
            return Err(Error::Field("surface height"));
        }
        self.surfaces.insert([x, z], height);
        Ok(height)
    }

    fn first(
        &mut self,
        base: Pos,
        accepts: &mut impl FnMut(Pos) -> bool,
    ) -> Result<Option<(Pos, Location<'a>)>, Error> {
        let rotation = TURNS[draw(&mut self.random, 4)?];
        let pool = self.pool(&self.rule.start_pool)?;
        let index = draw(&mut self.random, pool.entries.len())?;
        let Some(element) = pool.entries[index].as_deref() else {
            return Ok(None);
        };
        let mut anchor = [0; 3];
        if let Some(name) = &self.rule.anchor {
            let joints = element.connectors([0; 3], rotation, &mut self.random)?;
            let Some(named) = joints.iter().find(|j| j.joint.name.as_ref() == Some(name)) else {
                return Ok(None);
            };
            anchor = named.position;
        }
        let mut origin: Pos = std::array::from_fn(|i| base[i] - anchor[i]);
        let mut area = bounds(element, origin, rotation)?;
        // Java integer division rounds toward zero on negative coordinates.
        let center = |i: usize| i32::midpoint(area.min[i], area.max[i]);
        let (x, z) = (center(0), center(2));
        let target = if self.rule.surface {
            let allowed =
                (-16..=79).any(|q| accepts([x.div_euclid(4) * 4, q * 4, z.div_euclid(4) * 4]));
            if !allowed {
                return Ok(None);
            }
            base[1] + self.surface(x, z)?
        } else {
            origin[1]
        };
        let dy = target - area.min[1] - 1;
        origin[1] += dy;
        area = moved(area, [0, dy, 0]);
        let [min_y, max_y] = self.source.dimensions;
        if self.rule.padding > 0
            && (area.min[1] < min_y + self.rule.padding || area.max[1] > max_y - self.rule.padding)
        {
            return Ok(None);
        }
        let root = Location {
            element,
            origin,
            rotation,
            bounds: area,
            ground: 1,
        };
        Ok(Some(([x, target + anchor[1], z], root)))
    }

    fn expand(&mut self, index: usize, outer: usize, depth: i32) -> Result<(), Error> {
        let parent = self.pieces[index].location;
        let mut interior = None;
        for joint in parent
            .element
            .connectors(parent.origin, parent.rotation, &mut self.random)?
        {
            let pool = self.pool(&joint.joint.pool)?;
            let fallback = self.source.catalog.pool(&pool.fallback)?;
            let space = if contains(parent.bounds, joint.exit()) {
                *interior.get_or_insert_with(|| {
                    let slot = self.spaces.len();
                    self.spaces.push(Space {
                        limit: parent.bounds,
                        occupied: Vec::new(),
                    });
                    slot
                })
            } else {
                outer
            };
            let mut candidates = Vec::new();
            if depth != self.rule.depth {
                candidates.extend(pool.entries.iter().map(Option::as_deref));
                shuffle(&mut self.random, &mut candidates)?;
            }
            let split = candidates.len();
            candidates.extend(fallback.entries.iter().map(Option::as_deref));
            shuffle(&mut self.random, &mut candidates[split..])?;
            // An empty pool element stops the search for this connector.
            for candidate in candidates {
                let Some(element) = candidate else {
                    break;
                };
                if self.attach(index, space, depth, joint, element)? {
                    break;
                }
            }
        }
        Ok(())
    }

    fn expansion(&self, area: Bounds, joints: &[Connector<'_>]) -> Result<i32, Error> {
        if !self.rule.expansion || area.max[1] - area.min[1] >= 16 {
            return Ok(0);
        }
        let mut height = 0;
        for joint in joints {
            if contains(area, joint.exit()) {
                let pool = self.pool(&joint.joint.pool)?;
                let fallback = self.source.catalog.pool(&pool.fallback)?;
                height = height.max(pool.height).max(fallback.height);
            }
        }
        Ok(height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_blocks_fit_and_shared_blocks_collide() {
        let space = Space {
            limit: Bounds {
                min: [-8; 3],
                max: [8; 3],
            },
            occupied: vec![Bounds {
                min: [-4; 3],
                max: [-1; 3],
            }],
        };
        let cube = Bounds {
            min: [0; 3],
            max: [7; 3],
        };
        assert!(space.fits(moved(cube, [1; 3])));
        assert!(space.fits(moved(cube, [0, -2, -2])));
        assert!(!space.fits(moved(cube, [-1; 3])));
        assert!(!space.fits(moved(cube, [2, 0, 0])));
        assert!(!space.fits(moved(cube, [-9, 0, 0])));
    }

    #[test]
    fn higher_priority_preempts_queued_work_without_reordering_ties() {
        let pending = |index, priority| Pending {
            priority,
            index: Reverse(index),
            space: 0,
            depth: 1,
        };
        let mut queue = BinaryHeap::from([pending(1, 0), pending(2, 5), pending(3, 5)]);
        assert_eq!(queue.pop().unwrap().index.0, 2);
        queue.push(pending(4, 6));
        queue.push(pending(5, 5));
        for index in [4, 3, 5, 1] {
            assert_eq!(queue.pop().unwrap().index.0, index);
        }
    }
}
