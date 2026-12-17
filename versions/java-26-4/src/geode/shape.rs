//! Shape draws and inverse-distance thresholds using stock codec defaults.

use super::{DepositWorld, Error, Geode, NormalNoise, Pos, Random, RandomSource};

pub(super) enum Layer {
    Filling,
    Crack,
    Inner,
    Middle,
    Outer,
}

struct Point {
    at: Pos,
    offset: i32,
}

fn field(points: &[Point], [x, y, z]: Pos, noise: f64) -> f64 {
    let mut value = 0.0;
    for point in points {
        let [px, py, pz] = point.at;
        let squared = (x - px).pow(2) + (y - py).pow(2) + (z - pz).pow(2);
        // Add noise once per point before accumulating. Multiplying the
        // noise by the point count at the end would change rounding.
        value += 1.0 / f64::from(squared + point.offset).sqrt() + noise;
    }
    value
}

pub(super) struct Shape {
    points: Vec<Point>,
    crack: Vec<Point>,
    filling: f64,
    inner: f64,
    middle: f64,
    outer: f64,
    crack_threshold: f64,
}

impl Shape {
    pub(super) fn draw(
        geode: &Geode,
        world: &impl DepositWorld,
        [x, y, z]: Pos,
        random: &mut Random,
    ) -> Result<Option<Self>, Error> {
        let count = random.next_int_bound(2)? + 3;
        let [min, max] = geode.wall;
        let scale = f64::from(count) / f64::from(max);
        let size = 2.0 + random.next_double() / 2.0 + if count > 3 { scale } else { 0.0 };
        let has_crack = f64::from(random.next_float()) < geode.crack_chance;
        let mut invalid = 0;
        let mut points = Vec::with_capacity(4);
        for _ in 0..count {
            let mut distance = || random.next_int_bound(max - min + 1).map(|d| min + d);
            let at = [x + distance()?, y + distance()?, z + distance()?];
            if geode.read(world, at)?.invalid {
                invalid += 1;
                if invalid > geode.invalid_limit {
                    return Ok(None);
                }
            }
            points.push(Point {
                at,
                offset: random.next_int_bound(2)? + 1,
            });
        }
        let mut crack = Vec::new();
        if has_crack {
            let span = count * 2 + 1;
            let [dx, dz] = match random.next_int_bound(4)? {
                0 => [span, 0],
                1 => [0, span],
                2 => [span, span],
                _ => [0, 0],
            };
            for dy in [7, 5, 1] {
                crack.push(Point {
                    at: [x + dx, y + dy, z + dz],
                    offset: 2,
                });
            }
        }
        Ok(Some(Self {
            points,
            crack,
            filling: 1.0 / 1.7_f64.sqrt(),
            inner: 1.0 / (2.2 + scale).sqrt(),
            middle: 1.0 / (3.2 + scale).sqrt(),
            outer: 1.0 / (4.2 + scale).sqrt(),
            crack_threshold: 1.0 / size.sqrt(),
        }))
    }

    pub(super) fn layers<'a>(
        &'a self,
        noise: &'a NormalNoise,
        [x, y, z]: Pos,
    ) -> impl Iterator<Item = (Pos, Layer)> + 'a {
        // BlockPos.betweenClosed increments X, then Y, then Z.
        (z - 16..=z + 16)
            .flat_map(move |bz| {
                (y - 16..=y + 16).flat_map(move |by| (x - 16..=x + 16).map(move |bx| [bx, by, bz]))
            })
            .filter_map(move |at| self.layer(noise, at).map(|layer| (at, layer)))
    }

    fn layer(&self, noise: &NormalNoise, at: Pos) -> Option<Layer> {
        let [x, y, z] = at.map(f64::from);
        let perturbation = f64::from(noise.sample(x, y, z)) * 0.05;
        let shell = field(&self.points, at, perturbation);
        if shell < self.outer {
            return None;
        }
        Some(if shell >= self.filling {
            Layer::Filling
        } else if !self.crack.is_empty()
            && field(&self.crack, at, perturbation) >= self.crack_threshold
        {
            Layer::Crack
        } else if shell >= self.inner {
            Layer::Inner
        } else if shell >= self.middle {
            Layer::Middle
        } else {
            Layer::Outer
        })
    }
}
