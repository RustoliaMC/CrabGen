//! Cherry branches alternate between axial and vertical steps. Hanging
//! leaves are attempted only below the perimeter of the two lowest rows.

use super::{
    Attempt, Error, Logs, Pos, RandomSource, Size, Tree, TreeWorld,
    decorators::chance,
    trunk::{self, Attachment, SIDES},
    up,
};
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub(super) struct Branches {
    start: [i32; 2],
    end: Size,
    length: Size,
}

fn offsets(v: &Value) -> Result<[i32; 2], Error> {
    let field = |key: &str| {
        v[key]
            .as_i64()
            .and_then(|x| i32::try_from(x).ok())
            .filter(|x| (-16..=0).contains(x))
            .ok_or(Error::Field("cherry branch offset"))
    };
    let [lo, hi] = [field("min_inclusive")?, field("max_inclusive")?];
    if hi <= lo {
        return Err(Error::Field("cherry branch range"));
    }
    Ok([lo, hi])
}

impl Branches {
    pub(super) fn parse(v: &Value) -> Result<Self, Error> {
        let count = &v["branch_count"];
        let weights = count["distribution"]
            .as_array()
            .ok_or(Error::Field("branch count"))?;
        // Vanilla uses three evenly weighted entries in ascending order.
        if count["type"] != "minecraft:weighted_list"
            || weights.len() != 3
            || weights
                .iter()
                .zip(1..=3)
                .any(|(entry, n)| entry["data"] != n || entry["weight"] != 1)
            || v["branch_end_offset_from_top"]["type"] != "minecraft:uniform"
        {
            return Err(Error::Field("cherry branch profile"));
        }
        let start = offsets(&v["branch_start_offset_from_top"])?;
        let [lo, hi] = offsets(&v["branch_end_offset_from_top"])?;
        Ok(Self {
            start,
            end: Size::Uniform(lo, hi),
            length: Size::parse(&v["branch_horizontal_length"])?,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Crown {
    corner: f32,
    gap: f32,
    hang: f32,
    extend: f32,
}

impl Crown {
    pub(super) fn parse(v: &Value) -> Result<Self, Error> {
        Ok(Self {
            corner: chance(&v["corner_hole_chance"])?,
            gap: chance(&v["wide_bottom_layer_hole_chance"])?,
            hang: chance(&v["hanging_leaves_chance"])?,
            extend: chance(&v["hanging_leaves_extension_chance"])?,
        })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn cherry(
        &mut self,
        at: Pos,
        height: i32,
        logs: Logs,
        profile: Branches,
    ) -> Result<Vec<Attachment>, Error> {
        let [lo, hi] = profile.start;
        let first = (height - 1 + Size::Uniform(lo, hi).sample(self.random)?).max(0);
        // A one-value interval still consumes a bounded integer draw.
        let mut second = (height - 1 + Size::Uniform(lo, hi - 1).sample(self.random)?).max(0);
        second += i32::from(second >= first);
        let count = 1 + self.random.next_int_bound(3)?;
        let stem = match count {
            1 => first + 1,
            2 => first.max(second) + 1,
            _ => height,
        };
        for dy in 0..stem {
            self.log(up(at, dy), logs.vertical())?;
        }
        let mut crowns = Vec::with_capacity(3);
        if count == 3 {
            crowns.push(Attachment::single(up(at, stem), 0));
        }
        let [dx, dz] = trunk::direction(self.random)?;
        for (level, side) in [(first, [dx, dz]), (second, [-dx, -dz])]
            .into_iter()
            .take(count.cast_unsigned() as usize)
        {
            let end = height - 1 + profile.end.sample(self.random)?;
            let extra = i32::from(level < stem - 1 || end < level);
            let length = profile.length.sample(self.random)? + extra;
            if length <= extra {
                return Err(Error::Field("branch length"));
            }
            let mut pos = up(at, level);
            let horizontal = logs.axis(side[0], side[1]);
            for _ in 0..=extra {
                pos[0] += side[0];
                pos[2] += side[1];
                self.log(pos, horizontal)?;
            }
            self.cherry_walk(&mut pos, side, length - 1 - extra, end - level, logs)?;
            crowns.push(Attachment::single(up(pos, 1), 0));
        }
        Ok(crowns)
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "remaining branch lengths are bounded, and vanilla divides two floats"
    )]
    fn cherry_walk(
        &mut self,
        pos: &mut Pos,
        [dx, dz]: [i32; 2],
        horizontal: i32,
        dy: i32,
        logs: Logs,
    ) -> Result<(), Error> {
        let mut vertical = dy.abs();
        let step = dy.signum();
        for remaining in (1..=horizontal + vertical).rev() {
            let axis = if self.random.next_float() < vertical as f32 / remaining as f32 {
                pos[1] += step;
                vertical -= 1;
                logs.vertical()
            } else {
                pos[0] += dx;
                pos[2] += dz;
                logs.axis(dx, dz)
            };
            self.log(*pos, axis)?;
        }
        Ok(())
    }

    pub(super) fn cherry_crown(
        &mut self,
        tree: &Tree,
        center: Pos,
        height: i32,
        radius: i32,
        crown: Crown,
    ) -> Result<(), Error> {
        for dy in (-2..=height - 3).rev() {
            let width = if dy == height - 3 {
                radius - 2
            } else if dy == height - 4 || dy == -2 {
                radius - 1
            } else {
                radius
            };
            for dx in -width..=width {
                for dz in -width..=width {
                    let edge = dx.abs() == width || dz.abs() == width;
                    if dy == -1 && edge && self.random.next_float() < crown.gap {
                        continue;
                    }
                    let corner = dx.abs() == width && dz.abs() == width;
                    let cut = if width > 2 {
                        corner
                            || (dx.abs() + dz.abs() > 2 * width - 2
                                && self.random.next_float() < crown.corner)
                    } else {
                        corner && self.random.next_float() < crown.corner
                    };
                    if !cut {
                        self.leaf(tree, [center[0] + dx, center[1] + dy, center[2] + dz])?;
                    }
                }
            }
            if dy < 0 {
                self.cherry_fringe(tree, center, width, dy, crown)?;
            }
        }
        Ok(())
    }

    fn cherry_fringe(
        &mut self,
        tree: &Tree,
        [x, y, z]: Pos,
        radius: i32,
        dy: i32,
        crown: Crown,
    ) -> Result<(), Error> {
        for [dx, dz] in SIDES {
            for step in -radius..radius {
                let above = [
                    x - dz * radius + dx * step,
                    y + dy,
                    z + dx * radius + dz * step,
                ];
                if !self.foliage.contains(&above) {
                    continue;
                }
                let start = (x - above[0]).abs() + (z - above[2]).abs() - dy;
                let mut pos = above;
                for (distance, chance) in (start..).zip([crown.hang, crown.extend]) {
                    if distance >= 7 || self.random.next_float() > chance {
                        break;
                    }
                    pos[1] -= 1;
                    let old = self.foliage.len();
                    self.leaf(tree, pos)?;
                    if old == self.foliage.len() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
