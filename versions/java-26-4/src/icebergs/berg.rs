//! Construct the visible iceberg, smooth it in place, extend it below sea
//! level, then optionally carve a slanted hole through both halves.

use super::{
    Error, Icebergs, InvalidBound, Material, OreWorld, Pos, Random, RandomSource, SEA_LEVEL,
    StateId,
    geometry::{self, Rotation},
};

pub(super) struct Berg<'a> {
    rules: &'a Icebergs,
    center: [i32; 2],
    ice: StateId,
    snow: bool,
    angle: f64,
    rotation: Rotation,
    major: i32,
    minor: i32,
    elongated: bool,
    height: i32,
    depth: i32,
    width: i32,
    reach: i32,
}

impl<'a> Berg<'a> {
    pub(super) fn draw(
        rules: &'a Icebergs,
        [x, _, z]: Pos,
        ice: StateId,
        random: &mut Random,
    ) -> Result<Self, InvalidBound> {
        let snow = random.next_double() > 0.7;
        let angle = random.next_double() * 2.0 * std::f64::consts::PI;
        let major = 11 - random.next_int_bound(5)?;
        let minor = 3 + random.next_int_bound(3)?;
        let elongated = random.next_double() > 0.7;
        let mut height = if elongated {
            random.next_int_bound(6)? + 6
        } else {
            random.next_int_bound(15)? + 3
        };
        if !elongated && random.next_double() > 0.9 {
            height += random.next_int_bound(19)? + 7;
        }
        let depth = (height + random.next_int_bound(11)?).min(18);
        let width = (height + random.next_int_bound(7)? - random.next_int_bound(5)?).min(11);
        Ok(Self {
            rules,
            center: [x, z],
            ice,
            snow,
            angle,
            rotation: Rotation::new(angle),
            major,
            minor,
            elongated,
            height,
            depth,
            width,
            reach: if elongated { major } else { 11 },
        })
    }

    fn pos(&self, [dx, dy, dz]: Pos) -> Pos {
        [self.center[0] + dx, SEA_LEVEL + dy, self.center[1] + dz]
    }

    pub(super) fn place(
        &self,
        world: &mut impl OreWorld,
        random: &mut Random,
    ) -> Result<(), Error> {
        let span = -self.reach..self.reach;
        for x in span.clone() {
            for z in span.clone() {
                for y in 0..self.height {
                    let radius = if self.elongated {
                        geometry::ellipse(y, self.height, self.width)
                    } else {
                        geometry::round(y, self.height, self.width, random)?
                    };
                    // The game's asymmetric X-only guard matters to draw order.
                    if self.elongated || x < radius {
                        self.generate(world, random, [x, y, z], radius, self.reach, self.height)?;
                    }
                }
            }
        }
        self.smooth(world)?;
        for x in span.clone() {
            for z in span.clone() {
                for down in 1..self.depth {
                    let major = if self.elongated {
                        geometry::submerged(down, self.depth, self.reach)
                    } else {
                        self.reach
                    };
                    let radius = geometry::steep(down, self.depth, self.width, random);
                    if x < radius {
                        self.generate(world, random, [x, -down, z], radius, major, self.depth)?;
                    }
                }
            }
        }
        if random.next_double() > if self.elongated { 0.1 } else { 0.7 } {
            self.cut(world, random)?;
        }
        Ok(())
    }

    fn generate(
        &self,
        world: &mut impl OreWorld,
        random: &mut Random,
        local @ [x, y, z]: Pos,
        radius: i32,
        major: i32,
        total: i32,
    ) -> Result<(), Error> {
        let distance = if self.elongated {
            let minor = if y > 0 && total - y <= 3 {
                self.minor - (4 - (total - y))
            } else {
                self.minor
            };
            self.rotation.distance(x, z, major, minor)
        } else {
            geometry::circle(x, z, radius, random)
        };
        if distance < 0.0 {
            let edge = if self.elongated {
                -0.5
            } else {
                f64::from(-6 - random.next_int_bound(3)?)
            };
            if distance > edge && random.next_double() > 0.9 {
                return Ok(());
            }
            self.fill(world, random, self.pos(local), total - y, total)?;
        }
        Ok(())
    }

    fn fill(
        &self,
        world: &mut impl OreWorld,
        random: &mut Random,
        at: Pos,
        from_top: i32,
        total: i32,
    ) -> Result<(), Error> {
        let current = self.rules.read(world, at)?;
        if matches!(
            current,
            Material::Air | Material::SnowBlock | Material::Ice | Material::Water
        ) {
            let cap = !self.elongated || random.next_double() > 0.05;
            let divisor = if self.elongated { 3 } else { 2 };
            let snow = self.snow
                && current != Material::Water
                && f64::from(from_top)
                    <= f64::from(random.next_int_bound((total / divisor).max(1))?)
                        + f64::from(total) * 0.6
                && cap;
            world.set_block(at, if snow { self.rules.snow } else { self.ice })?;
        }
        Ok(())
    }

    fn smooth(&self, world: &mut impl OreWorld) -> Result<(), Error> {
        let extent = if self.elongated {
            self.major
        } else {
            self.width / 2
        };
        for dx in -extent..=extent {
            for dz in -extent..=extent {
                for dy in 0..=self.height {
                    let at @ [x, y, z] = self.pos([dx, dy, dz]);
                    let current = self.rules.read(world, at)?;
                    if !current.iceberg() && current != Material::Snow {
                        continue;
                    }
                    if self.rules.read(world, [x, y - 1, z])? == Material::Air {
                        world.set_block(at, self.rules.air)?;
                        world.set_block([x, y + 1, z], self.rules.air)?;
                    } else if current.iceberg() {
                        let mut open = 0;
                        for side in [[x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]] {
                            open += i32::from(!self.rules.read(world, side)?.iceberg());
                        }
                        if open >= 3 {
                            world.set_block(at, self.rules.air)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn cut(&self, world: &mut impl OreWorld, random: &mut Random) -> Result<(), Error> {
        let sign_x = if random.next_bool() { -1 } else { 1 };
        let sign_z = if random.next_bool() { -1 } else { 1 };
        let mut dx = self.cut_offset(random)?;
        let mut dz = self.cut_offset(random)?;
        // Both preliminary offsets consume draws even when overwritten.
        let angle = if self.elongated {
            dx = random.next_int_bound((self.major - 5).max(1))?;
            dz = dx;
            self.angle + std::f64::consts::FRAC_PI_2
        } else {
            random.next_double() * 2.0 * std::f64::consts::PI
        };
        let rotation = Rotation::new(angle);
        let offset = [dx * sign_x, dz * sign_z];
        for y in 0..self.height - 3 {
            let radius = geometry::round(y, self.height, self.width, random)?;
            self.carve(world, radius, y, rotation, offset)?;
        }
        let mut y = -1;
        // The lower cutoff draws again at every test, including the last.
        while y > -self.height + random.next_int_bound(5)? {
            let radius = geometry::steep(-y, self.height, self.width, random);
            self.carve(world, radius, y, rotation, offset)?;
            y -= 1;
        }
        Ok(())
    }

    fn cut_offset(&self, random: &mut Random) -> Result<i32, InvalidBound> {
        let half = self.width / 2;
        let first = random.next_int_bound((half - 2).max(1))?;
        if random.next_bool() {
            Ok(half + 1 - random.next_int_bound((self.width - half - 1).max(1))?)
        } else {
            Ok(first)
        }
    }

    fn carve(
        &self,
        world: &mut impl OreWorld,
        radius: i32,
        dy: i32,
        rotation: Rotation,
        [offset_x, offset_z]: [i32; 2],
    ) -> Result<(), Error> {
        let major = radius + 1 + self.major / 3;
        let minor = (radius - 3).min(3) + self.minor / 2 - 1;
        for dx in -major..major {
            for dz in -major..major {
                if rotation.distance(dx - offset_x, dz - offset_z, major, minor) < 0.0 {
                    let at @ [x, y, z] = self.pos([dx, dy, dz]);
                    if !self.rules.read(world, at)?.iceberg() {
                        continue;
                    }
                    if dy < 0 {
                        world.set_block(at, self.rules.water)?;
                    } else {
                        world.set_block(at, self.rules.air)?;
                        let above = [x, y + 1, z];
                        if self.rules.read(world, above)? == Material::Snow {
                            world.set_block(above, self.rules.air)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
