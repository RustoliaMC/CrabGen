//! Wide paired ceiling and floor columns with a shared lateral wind.

use super::{
    Cell, Error, IceCaves, Material, OreWorld, Pos, Random, RandomSource, STONE, StateId, local,
    whole,
};
use crate::{
    carvers::{cos, sin},
    decoration::HeightSource,
};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy)]
struct Wind {
    y: i32,
    delta: [f64; 2],
    limit: i32,
}

impl Wind {
    fn offset(self, [x, y, z]: Pos) -> Pos {
        let [dx, dz] = self
            .delta
            .map(|d| whole((d * f64::from(self.y - y)).floor()).clamp(-self.limit, self.limit));
        [x + dx, y, z + dz]
    }
}

#[derive(Debug)]
struct Shape {
    root: Pos,
    step: i32,
    radius: i32,
    bluntness: f64,
    scale: f64,
}

impl Shape {
    fn height(&self, distance: f32) -> i32 {
        let radius = f64::from(self.radius);
        let ratio = f64::from(distance).max(self.bluntness) / radius * 0.384;
        let upper = 0.75 * ratio.powf(4.0 / 3.0);
        let lower = ratio.powf(2.0 / 3.0);
        let log = (1.0 / 3.0) * ratio.ln();
        whole((self.scale * (upper - lower - log)).max(0.0) / 0.384 * radius)
    }

    fn embedded(
        &self,
        rules: &IceCaves,
        world: &impl OreWorld,
        at @ [x, y, z]: Pos,
    ) -> Result<bool, Error> {
        if rules.read(world, at)?.void_or_liquid() {
            return Ok(false);
        }
        let mut angle = 0.0;
        let r = local(self.radius);
        while angle < TAU {
            let dx = whole(f64::from(cos(angle) * r));
            let dz = whole(f64::from(sin(angle) * r));
            if rules.read(world, [x + dx, y, z + dz])?.void_or_liquid() {
                return Ok(false);
            }
            angle += 6.0 / r;
        }
        Ok(true)
    }

    fn anchor(
        &mut self,
        rules: &IceCaves,
        world: &impl OreWorld,
        wind: Wind,
    ) -> Result<bool, Error> {
        while self.radius > 1 {
            let mut at = self.root;
            for _ in 0..self.height(0.0).min(10) {
                if rules.read(world, at)?.material == Material::Lava {
                    return Ok(false);
                }
                if self.embedded(rules, world, wind.offset(at))? {
                    self.root = at;
                    return Ok(true);
                }
                at[1] -= self.step;
            }
            self.radius /= 2;
        }
        Ok(false)
    }

    fn place(
        &self,
        rules: &IceCaves,
        world: &mut impl OreWorld,
        wind: Wind,
        block: StateId,
        random: &mut Random,
    ) -> Result<(), Error> {
        let [x, y, z] = self.root;
        for dx in -self.radius..=self.radius {
            for dz in -self.radius..=self.radius {
                let distance = local(dx * dx + dz * dz).sqrt();
                if distance > local(self.radius) {
                    continue;
                }
                let mut len = self.height(distance);
                if len <= 0 {
                    continue;
                }
                if f64::from(random.next_float()) < 0.2 {
                    let scale = random.next_float() * (1.0 - 0.8) + 0.8;
                    len = whole(f64::from(local(len) * scale));
                }
                let mut pos = [x + dx, y, z + dz];
                let column = [pos[0], pos[2]];
                let top = if self.step > 0 {
                    world
                        .height(HeightSource::WorldSurfaceWg, column)
                        .ok_or(Error::Height(column))?
                } else {
                    i32::MAX
                };
                let mut placed = false;
                for _ in 0..len {
                    if pos[1] >= top {
                        break;
                    }
                    let target = wind.offset(pos);
                    let existing = rules.read(world, target)?;
                    if existing.void_or_liquid() {
                        placed = true;
                        IceCaves::write(world, target, block)?;
                    } else if placed && existing.has(STONE) {
                        break;
                    }
                    pos[1] += self.step;
                }
            }
        }
        Ok(())
    }
}

impl IceCaves {
    pub(super) fn large(
        &self,
        world: &mut impl OreWorld,
        at @ [x, y, z]: Pos,
        profile: &super::config::Large,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let Some(column) = self.scan(world, at, 30, Cell::open, |s| {
            s.has(profile.replace) || s.id == profile.base || s.material == Material::Lava
        })?
        else {
            return Ok(false);
        };
        let (Some(bottom), Some(top)) = (column.floor, column.ceiling) else {
            return Ok(false);
        };
        let height = top - bottom - 1;
        if height < 4 {
            return Ok(false);
        }
        // The clamped provider supplies the legal range. The actual draw
        // uses a second upper bound based on this particular cave's height.
        let max = whole(f64::from(local(height) * 0.33)).clamp(3, 16);
        let radius = 3 + random.next_int_bound(max - 2)?;
        let mut draw = |root, step, range: super::config::FloatRange| Shape {
            root,
            step,
            radius,
            bluntness: f64::from(range.draw(random)),
            scale: f64::from(profile.scale.draw(random)),
        };
        let mut down = draw([x, top - 1, z], -1, profile.ceiling);
        let mut up = draw([x, bottom + 1, z], 1, profile.floor);
        let mut wind = Wind {
            y,
            delta: [0.0; 2],
            limit: 16 - radius,
        };
        if radius >= 4 && down.bluntness >= f64::from(0.6_f32) && up.bluntness >= f64::from(0.6_f32)
        {
            let speed = profile.wind.draw(random);
            let angle = random.next_float() * PI;
            wind.delta = [f64::from(cos(angle) * speed), f64::from(sin(angle) * speed)];
        }
        // Both anchors see the same initial terrain. Downward writes
        // become visible before drawing the upward profile.
        let ceiling = down.anchor(self, world, wind)?;
        let floor = up.anchor(self, world, wind)?;
        if ceiling {
            down.place(self, world, wind, profile.base, random)?;
        }
        if floor {
            up.place(self, world, wind, profile.base, random)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_floors_before_clipping_and_reverses_across_origin() {
        let wind = Wind {
            y: 32,
            delta: [0.25, -0.25],
            limit: 2,
        };
        assert_eq!(wind.offset([0, 33, 0]), [-1, 33, 0]);
        assert_eq!(wind.offset([0, 31, 0]), [0, 31, -1]);
        assert_eq!(wind.offset([0, 19, 0]), [2, 19, -2]);
    }

    #[test]
    fn blunt_center_preserves_the_plateau() {
        let shape = Shape {
            root: [0; 3],
            step: 1,
            radius: 10,
            bluntness: 0.75,
            scale: 1.0,
        };
        assert_eq!(shape.height(0.0), shape.height(0.75));
        assert!(shape.height(0.0) > shape.height(4.0));
        assert_eq!(shape.height(10.0), 0);
    }
}
