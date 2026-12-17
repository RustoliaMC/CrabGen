//! Form the 26.4 union of sphere intervals before testing replacement blocks.

use super::{Attempt, Error, OreWorld, Pos, Random, RandomSource};
use crate::{carvers, decoration::HeightSource};

// The largest pinned size is 64. It produces a horizontal radius of
// ceil(64/8) + ceil(64/16 + 1/2) = 13 blocks.
const MAX_WIDTH: usize = 26;

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x: i32,
    z: i32,
    width: i32,
    low: i32,
}

impl Bounds {
    fn new([x, y, z]: Pos, size: u8) -> Self {
        let size = i32::from(size);
        let margin = (size + 23) / 16;
        let radius = (size + 7) / 8 + margin;
        Self {
            x: x - radius,
            z: z - radius,
            width: radius * 2,
            low: y - 2 - margin,
        }
    }

    fn can_intersect(self, world: &impl OreWorld) -> Result<bool, Error> {
        for x in self.x..self.x + self.width {
            for z in self.z..self.z + self.width {
                let height = world
                    .height(HeightSource::OceanFloorWg, [x, z])
                    .filter(|v| (-64..=320).contains(v))
                    .ok_or(Error::Height([x, z]))?;
                if height >= self.low {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Sphere {
    center: [f64; 3],
    radius: f64,
}

#[derive(Debug, Clone, Copy)]
struct Column {
    low: i32,
    high: i32,
}

impl Column {
    const EMPTY: Self = Self {
        low: i32::MAX,
        high: i32::MIN,
    };
}

type Grid = [[Column; MAX_WIDTH]; MAX_WIDTH];

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java floors and ceils sphere limits to block coordinates"
)]
fn cover(grid: &mut Grid, bounds: Bounds, sphere: Sphere) {
    let [x, y, z] = sphere.center;
    let radius = sphere.radius;
    let span = |center: f64, origin: i32| {
        let low = ((center - radius).floor() as i32).max(origin);
        let high = ((center + radius).floor() as i32).min(origin + bounds.width - 1);
        low..=high
    };
    for bx in span(x, bounds.x) {
        let dx = f64::from(bx) + 0.5 - x;
        let remaining = radius * radius - dx * dx;
        if remaining <= 0.0 {
            continue;
        }
        for bz in span(z, bounds.z) {
            let dz = f64::from(bz) + 0.5 - z;
            let vertical = remaining - dz * dz;
            if vertical <= 0.0 {
                continue;
            }
            let extent = vertical.sqrt();
            let low = ((y - 0.5 - extent).floor() as i32 + 1).max(-64);
            let high = ((y - 0.5 + extent).ceil() as i32 - 1).min(319);
            if low <= high {
                // Both ranges are clipped to the size-checked grid above.
                let column = &mut grid[(bx - bounds.x).cast_unsigned() as usize]
                    [(bz - bounds.z).cast_unsigned() as usize];
                column.low = column.low.min(low);
                column.high = column.high.max(high);
            }
        }
    }
}

fn sample_spheres(
    random: &mut Random,
    start: [f64; 3],
    end: [f64; 3],
    size: u8,
    spheres: &mut [Sphere],
) {
    let mut maximum = 0.0_f64;
    for (i, sphere) in (0..size).zip(spheres.iter_mut()) {
        let t = f32::from(i) / f32::from(size);
        let center =
            std::array::from_fn(|axis| start[axis] + f64::from(t) * (end[axis] - start[axis]));
        let width = random.next_double() * f64::from(size) / 16.0;
        let wave = carvers::sin(std::f32::consts::PI * t) + 1.0;
        let radius = f64::midpoint(f64::from(wave) * width, 1.0);
        maximum = maximum.max(radius);
        *sphere = Sphere { center, radius };
    }
    let [dx, dy, dz] = std::array::from_fn(|axis| end[axis] - start[axis]);
    let step = (dx * dx + dy * dy + dz * dz).sqrt() / f64::from(size);
    // The game compares the ideal center spacing, before rounding the
    // interpolation fraction to single precision. Discard contained spheres.
    for index in 0..spheres.len() {
        let (prefix, following) = spheres.split_at_mut(index + 1);
        let sphere = &mut prefix[index];
        if sphere.radius <= 0.0 {
            continue;
        }
        for (distance, other) in (1_u8..).zip(following) {
            if other.radius <= 0.0 {
                continue;
            }
            let separation = f64::from(distance) * step;
            let delta = sphere.radius - other.radius;
            if delta * delta > separation * separation {
                if delta < 0.0 {
                    sphere.radius = -1.0;
                    break;
                }
                other.radius = -1.0;
            }
            if separation > maximum {
                break;
            }
        }
    }
}

impl<W: OreWorld> Attempt<'_, W> {
    pub(super) fn vein(&mut self, at: Pos) -> Result<bool, Error> {
        let size = self.feature.size;
        let angle = f64::from(self.random.next_float() * std::f32::consts::PI);
        let length = f64::from(size) / 8.0;
        let dx = angle.sin() * length;
        let dz = angle.cos() * length;
        let [x, y, z] = at;
        let mut endpoint_y = || self.random.next_int_bound(3).map(|n| f64::from(y + n - 2));
        let start = [f64::from(x) + dx, endpoint_y()?, f64::from(z) + dz];
        let end = [f64::from(x) - dx, endpoint_y()?, f64::from(z) - dz];
        let bounds = Bounds::new(at, size);
        if !bounds.can_intersect(self.world)? {
            return Ok(false);
        }
        let mut buffer = [Sphere::default(); 64];
        let spheres = &mut buffer[..usize::from(size)];
        sample_spheres(self.random, start, end, size, spheres);
        let mut grid = [[Column::EMPTY; MAX_WIDTH]; MAX_WIDTH];
        for sphere in spheres {
            if sphere.radius > 0.0 {
                cover(&mut grid, bounds, *sphere);
            }
        }
        let mut changed = false;
        for (x, row) in (bounds.x..bounds.x + bounds.width).zip(&grid) {
            for (z, column) in (bounds.z..bounds.z + bounds.width).zip(row) {
                for y in column.low..=column.high {
                    changed |= self.replace([x, y, z])?;
                }
            }
        }
        Ok(changed)
    }
}
