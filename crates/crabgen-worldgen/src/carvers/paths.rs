//! Draw start parameters on the feature stream, then follow independent
//! legacy streams for each cave tunnel, branch or canyon.

use super::{
    CarvingMask,
    config::{Canyon, Cave, Entry, Shape},
    geometry::Angles,
};
use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

type Starts = WorldgenRandom<LegacyRandom>;
type Result<T> = std::result::Result<T, InvalidBound>;

// The normal carvers use a range of four chunks on either side.
const SPAN: i32 = (4 * 2 - 1) * 16;

impl Entry {
    pub(super) fn carve(
        &self,
        rng: &mut Starts,
        origin: [i32; 2],
        mask: &mut CarvingMask,
    ) -> Result<()> {
        match &self.shape {
            Shape::Cave(cave) => {
                // VeryBiasedToBottomInt nests three independent bounded draws.
                let first = rng.next_int_bound(cave.count_max - cave.count_min + 1)?;
                let second = rng.next_int_bound(first + 1)?;
                let count = cave.count_min + rng.next_int_bound(second + 1)?;
                for _ in 0..count {
                    let position = self.start(rng, origin)?;
                    cave.carve(rng, position, mask)?;
                }
                Ok(())
            }
            Shape::Canyon(canyon) => {
                let position = self.start(rng, origin)?;
                canyon.carve(rng, position, mask)
            }
        }
    }

    fn start(&self, rng: &mut Starts, [x, z]: [i32; 2]) -> Result<[f64; 3]> {
        Ok([
            f64::from(x + rng.next_int_bound(16)?),
            f64::from(self.min_y + rng.next_int_bound(self.max_y - self.min_y + 1)?),
            f64::from(z + rng.next_int_bound(16)?),
        ])
    }
}

struct Heading {
    position: [f64; 3],
    yaw: f32,
    pitch: f32,
    yaw_delta: f32,
    pitch_delta: f32,
}

impl Heading {
    fn new(position: [f64; 3], yaw: f32, pitch: f32) -> Self {
        Self {
            position,
            yaw,
            pitch,
            yaw_delta: 0.0,
            pitch_delta: 0.0,
        }
    }

    fn advance(
        &mut self,
        random: &mut LegacyRandom,
        angles: Angles,
        pitch_decay: f32,
        turn: f32,
        pitch_memory: f32,
        yaw_memory: f32,
    ) {
        let horizontal = angles.cos(self.pitch);
        self.position[0] += f64::from(angles.cos(self.yaw) * horizontal);
        self.position[1] += f64::from(angles.sin(self.pitch));
        self.position[2] += f64::from(angles.sin(self.yaw) * horizontal);
        self.pitch = self.pitch * pitch_decay + self.pitch_delta * turn;
        self.yaw += self.yaw_delta * turn;
        let mut drift = || (random.next_float() - random.next_float()) * random.next_float();
        self.pitch_delta = self.pitch_delta * pitch_memory + drift() * 2.0;
        self.yaw_delta = self.yaw_delta * yaw_memory + drift() * 4.0;
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "step and length are at most 112"
)]
fn radius(angles: Angles, step: i32, length: i32, thickness: f32) -> f64 {
    let angle = PI * step as f32 / length as f32;
    1.5 + f64::from(angles.sin(angle) * thickness)
}

impl Cave {
    fn carve(&self, rng: &mut Starts, position: [f64; 3], mask: &mut CarvingMask) -> Result<()> {
        let shape = Tunnel {
            horizontal: f64::from(self.horizontal.sample(rng)),
            vertical: f64::from(self.vertical.sample(rng)),
            floor: f64::from(self.floor.sample(rng)),
        };
        let mut tunnels = 1;
        if rng.next_int_bound(4)? == 0 {
            let scale = f64::from(self.room.sample(rng));
            let width = 1.5 + f64::from(1.0 + rng.next_float() * 6.0);
            let [x, y, z] = position;
            shape.carve(mask, [x + 1.0, y, z], width, width * scale);
            tunnels += rng.next_int_bound(4)?;
        }
        for _ in 0..tunnels {
            let yaw = rng.next_float() * TAU;
            let pitch = (rng.next_float() - 0.5) / 4.0;
            let mut thickness = self.thickness.sample(rng);
            if self.bias && rng.next_int_bound(10)? == 0 {
                thickness *= rng.next_float() * rng.next_float() * 3.0 + 1.0;
            }
            let length = SPAN - rng.next_int_bound(SPAN / 4)?;
            let path = Path {
                seed: rng.next_long(),
                heading: Heading::new(position, yaw, pitch),
                thickness,
                start: 0,
                length,
                height_scale: f64::from(self.start),
            };
            shape.walk(mask, path)?;
        }
        Ok(())
    }
}

struct Path {
    seed: i64,
    heading: Heading,
    thickness: f32,
    start: i32,
    length: i32,
    height_scale: f64,
}

struct Tunnel {
    horizontal: f64,
    vertical: f64,
    floor: f64,
}

impl Tunnel {
    fn carve(&self, mask: &mut CarvingMask, center: [f64; 3], horizontal: f64, vertical: f64) {
        mask.ellipsoid(center, horizontal, vertical, |x, y, z, _| {
            y > self.floor && x * x + y * y + z * z < 1.0
        });
    }

    fn walk(&self, mask: &mut CarvingMask, path: Path) -> Result<()> {
        let Path {
            seed,
            mut heading,
            thickness,
            start,
            length,
            height_scale,
        } = path;
        let mut random = LegacyRandom::new(seed);
        let split = random.next_int_bound(length / 2)? + length / 4;
        let pitch_decay = if random.next_int_bound(6)? == 0 {
            0.92
        } else {
            0.7
        };
        for step in start..length {
            let width = radius(mask.angles, step, length, thickness);
            heading.advance(&mut random, mask.angles, pitch_decay, 0.1, 0.9, 0.75);
            if step == split && thickness > 1.0 {
                // Child thickness is at most one, so children cannot split again.
                for yaw in [heading.yaw - FRAC_PI_2, heading.yaw + FRAC_PI_2] {
                    self.walk(
                        mask,
                        Path {
                            seed: random.next_long(),
                            heading: Heading::new(heading.position, yaw, heading.pitch / 3.0),
                            thickness: random.next_float() * 0.5 + 0.5,
                            start: step,
                            length,
                            height_scale: 1.0,
                        },
                    )?;
                }
                break;
            }
            if random.next_int_bound(4)? == 0 {
                continue;
            }
            if !mask.reachable(heading.position, length - step, thickness) {
                break;
            }
            self.carve(
                mask,
                heading.position,
                width * self.horizontal,
                width * height_scale * self.vertical,
            );
        }
        Ok(())
    }
}

impl Canyon {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "vanilla truncates the scaled 112-block span to an integer"
    )]
    fn carve(&self, rng: &mut Starts, position: [f64; 3], mask: &mut CarvingMask) -> Result<()> {
        let yaw = rng.next_float() * TAU;
        let mut heading = Heading::new(position, yaw, self.pitch.sample(rng));
        let thickness = self.thickness.sample(rng);
        let length = (SPAN as f32 * self.distance.sample(rng)) as i32;
        let mut random = LegacyRandom::new(rng.next_long());
        let widths = self.widths(&mut random)?;
        for step in 0..length {
            let width = radius(mask.angles, step, length, thickness);
            let horizontal = width * f64::from(self.horizontal.sample(&mut random));
            let progress = 1.0 - (0.5 - step as f32 / length as f32).abs() * 2.0;
            let scale = self.default_factor + self.center_factor * progress;
            let vertical = f64::from(scale)
                * (width * f64::from(self.scale))
                * f64::from(random.next_float() * 0.25 + 0.75);
            heading.advance(&mut random, mask.angles, 0.7, 0.05, 0.8, 0.5);
            if random.next_int_bound(4)? == 0 {
                continue;
            }
            if !mask.reachable(heading.position, length - step, thickness) {
                break;
            }
            mask.ellipsoid(
                heading.position,
                horizontal,
                vertical,
                |x, y, z, block_y| {
                    let factor = widths[(block_y + 64 - 1).cast_unsigned() as usize];
                    (x * x + z * z) * f64::from(factor) + y * y / 6.0 < 1.0
                },
            );
        }
        Ok(())
    }

    fn widths(&self, random: &mut LegacyRandom) -> Result<[f32; 384]> {
        let mut widths = [0.0; 384];
        let mut factor = 1.0;
        for (index, width) in widths.iter_mut().enumerate() {
            if index == 0 || random.next_int_bound(self.smoothness)? == 0 {
                factor = 1.0 + random.next_float() * random.next_float();
            }
            *width = factor * factor;
        }
        Ok(widths)
    }
}
