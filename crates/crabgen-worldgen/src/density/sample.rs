//! Ordered evaluation of the compiled graph at block coordinates.

use super::{AquiferField, Binary, Id, Node, Router, Unary};
use crate::beardifier::Beardifier;
use crate::{spline, upscale::VerticalCell};
use std::cell::{Cell, OnceCell};

type Position = [i32; 3];
type Memo = Cell<Option<(Position, f32)>>;

#[derive(Debug, Clone, Copy)]
pub(super) enum Mode {
    Scalar,
    Volume,
}

/// Worker-local evaluation state. The cache is bounded by the graph size.
#[derive(Debug)]
pub struct Sampler<'a> {
    graph: &'a Router,
    structures: Option<&'a Beardifier>,
    mode: Mode,
    memo: Vec<Memo>,
    corners: Vec<OnceCell<Vec<Memo>>>,
    lines: Vec<Cell<Option<VerticalCell>>>,
}

/// A named density bound to one sampler. The graph's private node
/// indices cannot be reused with another seed, profile or release.
#[derive(Debug, Clone, Copy)]
pub struct Field<'a> {
    sampler: &'a Sampler<'a>,
    id: Id,
}

impl Field<'_> {
    /// Evaluate the bound density at absolute block coordinates.
    #[must_use]
    pub fn sample(self, at: Position) -> f32 {
        self.sampler.eval(self.id, at)
    }
}

impl<'a> Sampler<'a> {
    /// Resolve a reachable field once for repeated sampling.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<Field<'_>> {
        Some(Field {
            sampler: self,
            id: self.graph.resolve(name)?,
        })
    }

    pub(super) fn new(graph: &'a Router, mode: Mode) -> Self {
        Self {
            graph,
            structures: None,
            mode,
            memo: vec![Cell::new(None); graph.nodes.len()],
            corners: vec![OnceCell::new(); graph.nodes.len()],
            lines: match mode {
                Mode::Scalar => Vec::new(),
                Mode::Volume => vec![Cell::new(None); graph.nodes.len()],
            },
        }
    }

    pub(super) fn with_structures(mut self, influences: &'a Beardifier) -> Self {
        self.structures = Some(influences);
        self
    }

    /// Sample temperature, vegetation, continents, erosion, depth and ridges
    /// in resolver order at the supplied X, Y, Z block coordinates.
    #[must_use]
    pub fn climate(&self, at: Position) -> [f32; 6] {
        self.graph.climate.map(|id| self.eval(id, at))
    }

    /// Evaluate one aquifer input at the specified block position.
    #[must_use]
    pub fn aquifer(&self, field: AquiferField, at: Position) -> f32 {
        self.eval(self.graph.aquifer[field as usize], at)
    }

    /// Sample the final terrain density with the selected structure context.
    #[must_use]
    pub fn density(&self, at: Position) -> f32 {
        self.eval(self.graph.final_density, at)
    }

    /// Sample the interpolated preliminary surface estimate.
    #[must_use]
    pub fn surface(&self, at: Position) -> f32 {
        self.eval(self.graph.surface, at)
    }

    /// Evaluate a namespaced density reachable from this router, if present.
    #[must_use]
    pub fn named(&self, name: &str, at: Position) -> Option<f32> {
        self.graph.names.get(name).map(|&id| self.eval(id, at))
    }

    pub(crate) fn eval(&self, id: Id, at: Position) -> f32 {
        let slot = &self.memo[id.0];
        if let Some((point, value)) = slot.get()
            && point == at
        {
            return value;
        }
        let value = self.value(id, at);
        slot.set(Some((at, value)));
        value
    }

    // A 16×384×16 chunk spans at most 5×49×5 corners on the main grid.
    // Check exact coordinates on every hit so cross-chunk eviction, other
    // grids and negative origins cannot influence arithmetic.
    fn corner(&self, input: Id, size: Position, at: Position) -> f32 {
        let [dx, dy, dz] = size;
        let [x, y, z] = at;
        let index = (x.div_euclid(dx).rem_euclid(5) * 5 + z.div_euclid(dz).rem_euclid(5)) * 49
            + y.div_euclid(dy).rem_euclid(49);
        let entries = self.corners[input.0].get_or_init(|| vec![Cell::new(None); 5 * 5 * 49]);
        let entry = &entries[index.cast_unsigned() as usize];
        if let Some((point, value)) = entry.get()
            && point == at
        {
            return value;
        }
        let value = self.eval(input, at);
        entry.set(Some((at, value)));
        value
    }

    fn interpolate<const ACCUMULATE: bool>(
        &self,
        id: Id,
        at: Position,
        grid: super::Grid,
        input: Id,
    ) -> f32 {
        let [x, y, z] = at;
        let corner = |a, b, c| self.corner(input, grid.sizes(), [a, b, c]);
        match self.mode {
            Mode::Scalar if ACCUMULATE => grid.interpolated_value(at, corner),
            Mode::Scalar => grid.sample(x, y, z, corner),
            Mode::Volume => {
                let cached = &self.lines[id.0];
                let read = |line: VerticalCell| {
                    if ACCUMULATE {
                        line.accumulated(at)
                    } else {
                        line.get(at)
                    }
                };
                if let Some(value) = cached.get().and_then(read) {
                    return value;
                }
                let (value, line) = if ACCUMULATE {
                    grid.interpolated_cell(at, corner)
                } else {
                    grid.vertical_cell(at, corner)
                };
                cached.set(Some(line));
                value
            }
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "26.4 uses f32 for vertical density gradients"
    )]
    fn value(&self, id: Id, at: Position) -> f32 {
        let [x, y, z] = at;
        let get = |id: &Id| self.eval(*id, at);
        match &self.graph.nodes[id.0] {
            Node::Beardifier => self.structures.map_or(0.0, |pieces| pieces.sample(at)),
            Node::Constant(n) => *n,
            Node::Unary(op, id) => op.apply(get(id)),
            Node::Binary(op, left, right) => op.apply(get(left), get(right)),
            Node::Clamp { input, min, max } => get(input).clamp(*min, *max),
            Node::Gradient {
                from,
                to,
                base,
                slope,
            } => base + (y.clamp(*from, *to) - from) as f32 * slope,
            Node::Lerp {
                alpha,
                first,
                second,
            } => {
                let weight = get(alpha);
                match weight {
                    0.0 => get(first),
                    1.0 => get(second),
                    _ => {
                        let a = get(first);
                        a + weight * (get(second) - a)
                    }
                }
            }
            Node::Range {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                let v = get(input);
                get(if v >= *min && v < *max {
                    inside
                } else {
                    outside
                })
            }
            Node::Interval {
                input,
                thresholds,
                choices,
            } => {
                let v = get(input);
                get(&choices[thresholds.partition_point(|t| v >= *t)])
            }
            Node::Spline { coordinate, points } => {
                // The compiler checks that each spline has at least one knot.
                spline::sample(get(coordinate), points, get).unwrap_or(f32::NAN)
            }
            Node::Noise {
                sampler,
                scale,
                shift,
            } => {
                let axis = |i: usize| {
                    f64::from(at[i]) * scale[i] + f64::from(shift[i].as_ref().map_or(0.0, get))
                };
                sampler.sample(axis(0), axis(1), axis(2))
            }
            Node::ShiftA(noise) => {
                noise.sample(f64::from(x) * 0.25, 0.0, f64::from(z) * 0.25) * 4.0
            }
            Node::ShiftB(noise) => {
                noise.sample(f64::from(z) * 0.25, f64::from(x) * 0.25, 0.0) * 4.0
            }
            Node::Blended(noise) => noise.sample(x, y, z),
            Node::Upscale(grid, input) => self.interpolate::<false>(id, at, *grid, *input),
            Node::Interpolated(grid, input) => self.interpolate::<true>(id, at, *grid, *input),
            Node::Surface {
                density,
                upper,
                lower,
                step,
            } => self.find_surface(at, *density, get(upper), *lower, *step),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "Java floors the bounded vertical search to a whole cell and returns a float"
    )]
    fn find_surface(
        &self,
        [x, _, z]: Position,
        density: Id,
        upper: f32,
        lower: i32,
        step: i32,
    ) -> f32 {
        let mut y = (upper / step as f32).floor() as i32 * step;
        while y > lower {
            if self.eval(density, [x, y, z]) > 0.0 {
                return y as f32;
            }
            y -= step;
        }
        lower as f32
    }
}

impl Unary {
    fn apply(&self, v: f32) -> f32 {
        match self {
            Self::Abs => v.abs(),
            Self::Negate => -v,
            Self::Square => v * v,
            Self::Cube => v * v * v,
            Self::HalfNegative => {
                if v < 0.0 {
                    v * 0.5
                } else {
                    v
                }
            }
            Self::QuarterNegative => {
                if v < 0.0 {
                    v * 0.25
                } else {
                    v
                }
            }
            Self::Squeeze => {
                let a = v.clamp(-1.0, 1.0);
                a / 2.0 - a * a * a / 24.0
            }
        }
    }
}

impl Binary {
    fn apply(&self, a: f32, b: f32) -> f32 {
        match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
            Self::Min => a.min(b),
            Self::Max => a.max(b),
        }
    }
}
