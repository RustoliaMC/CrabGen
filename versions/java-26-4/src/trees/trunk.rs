//! Straight stems, forked acacias, bent azaleas and branching large oaks.

use super::{
    Attempt, BlockRegistry, Error, Pos, Random, RandomSource, Size, StateId, Tree, TreeWorld, up,
};
use crate::feature_values::replace;

#[derive(Debug, Clone, Copy)]
pub(super) enum Trunk {
    Straight,
    Cherry(super::cherry::Branches),
    DarkOak,
    Mangrove(super::mangrove::Profile),
    Poplar { above: Size, branches: Size },
    Giant { jungle: bool },
    Forked,
    Fancy,
    Bending { first: i32, length: Size },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Logs(pub(super) [StateId; 3]);

impl Logs {
    pub(super) fn resolve(blocks: &BlockRegistry, id: StateId) -> Result<Self, Error> {
        Ok(Self([
            replace(blocks, id, "axis", "x")?,
            id,
            replace(blocks, id, "axis", "z")?,
        ]))
    }
    pub(super) fn vertical(self) -> StateId {
        self.0[1]
    }
    pub(super) fn axis(self, dx: i32, dz: i32) -> StateId {
        let index = if dx == 0 && dz == 0 {
            1
        } else if dx.abs() >= dz.abs() {
            0
        } else {
            2
        };
        self.0[index]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Attachment {
    pub(super) center: Pos,
    pub(super) extra: i32,
    pub(super) double: bool,
}

impl Attachment {
    pub(super) fn single(center: Pos, extra: i32) -> Self {
        Self {
            center,
            extra,
            double: false,
        }
    }
}

pub(super) const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

pub(super) fn direction(random: &mut Random) -> Result<[i32; 2], Error> {
    let index = random.next_int_bound(4)?.cast_unsigned() as usize;
    Ok(SIDES[index])
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn trunk(
        &mut self,
        tree: &Tree,
        at: Pos,
        height: i32,
    ) -> Result<Vec<Attachment>, Error> {
        let log = tree.logs.vertical();
        match tree.trunk {
            Trunk::Straight => {
                for dy in 0..height {
                    self.log(up(at, dy), log)?;
                }
                Ok(vec![Attachment::single(up(at, height), 0)])
            }
            Trunk::DarkOak => self.dark_oak(at, height, log),
            Trunk::Mangrove(profile) => self.mangrove(at, height, log, profile),
            Trunk::Poplar { above, branches } => {
                self.poplar(at, height, tree.logs, above, branches)
            }
            Trunk::Cherry(profile) => self.cherry(at, height, tree.logs, profile),
            Trunk::Giant { jungle } => self.giant(at, height, log, jungle),
            Trunk::Forked => self.forked(at, height, log),
            Trunk::Fancy => self.fancy(at, height + 2, tree.logs),
            Trunk::Bending { first, length } => self.bending(at, height, log, first, length),
        }
    }

    fn bending(
        &mut self,
        mut at: Pos,
        height: i32,
        log: StateId,
        first: i32,
        length: Size,
    ) -> Result<Vec<Attachment>, Error> {
        let mut crowns = Vec::new();
        let [dx, dz] = direction(self.random)?;
        for layer in 0..height {
            if layer + 1 >= height - 1 + self.random.next_int_bound(2)? {
                at[0] += dx;
                at[2] += dz;
            }
            self.log(at, log)?;
            if layer >= first {
                crowns.push(Attachment::single(at, 0));
            }
            at[1] += 1;
        }
        // The horizontal extension includes its starting point. Every
        // attachment gets its own spread attempts even when a log failed.
        for _ in 0..=length.sample(self.random)? {
            self.log(at, log)?;
            crowns.push(Attachment::single(at, 0));
            at[0] += dx;
            at[2] += dz;
        }
        Ok(crowns)
    }

    fn forked(
        &mut self,
        [x, y, z]: Pos,
        height: i32,
        log: StateId,
    ) -> Result<Vec<Attachment>, Error> {
        let mut crowns = Vec::with_capacity(2);
        let [dx, dz] = direction(self.random)?;
        let fork = height - self.random.next_int_bound(4)? - 1;
        let end = fork + 3 - self.random.next_int_bound(3)?;
        let (mut px, mut pz) = (x, z);
        let mut top = None;
        for dy in 0..height {
            if (fork..end).contains(&dy) {
                px += dx;
                pz += dz;
            }
            if self.log([px, y + dy, pz], log)? {
                top = Some(y + dy + 1);
            }
        }
        if let Some(level) = top {
            crowns.push(Attachment::single([px, level, pz], 1));
        }
        let other = direction(self.random)?;
        if other != [dx, dz] {
            let start = fork - self.random.next_int_bound(2)? - 1;
            let end = (start + 1 + self.random.next_int_bound(3)?).min(height);
            let mut pos = [x, y, z];
            let mut top = None;
            for dy in start.max(1)..end {
                pos[0] += other[0];
                pos[1] = y + dy;
                pos[2] += other[1];
                if self.log(pos, log)? {
                    top = Some(pos[1] + 1);
                }
            }
            if let Some(level) = top {
                crowns.push(Attachment::single([pos[0], level, pos[2]], 0));
            }
        }
        Ok(crowns)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "vanilla floors horizontal offsets and truncates branch bases toward zero"
    )]
    fn fancy(&mut self, [x, y, z]: Pos, height: i32, logs: Logs) -> Result<Vec<Attachment>, Error> {
        let top = y + (f64::from(height) * 0.618).floor() as i32;
        let mut branches = vec![([x, y + height - 5, z], top)];
        // The 26.4 branch-count expression is capped at one. Candidates
        // are collected before the first trunk log is written.
        for layer in (0..=height - 5).rev() {
            let Some(scale) = branch_scale(height, layer) else {
                continue;
            };
            let radius = f64::from(scale) * (f64::from(self.random.next_float()) + 0.328);
            let angle = f64::from(self.random.next_float() * 2.0) * std::f64::consts::PI;
            let dx = (radius * angle.sin() + 0.5).floor() as i32;
            let dz = (radius * angle.cos() + 0.5).floor() as i32;
            let point = [x + dx, y + layer - 1, z + dz];
            if !self.limb(point, up(point, 5), None)? {
                continue;
            }
            let length = f64::from(dx * dx + dz * dz).sqrt();
            let base = (f64::from(point[1]) - length * 0.381).min(f64::from(top)) as i32;
            if self.limb([x, base, z], point, None)? {
                branches.push((point, base));
            }
        }
        self.limb([x, y, z], [x, top, z], Some(logs))?;
        let mut crowns = Vec::with_capacity(branches.len());
        for (point, base) in branches {
            if f64::from(base - y) < f64::from(height) * 0.2 {
                continue;
            }
            let root = [x, base, z];
            if root != point {
                self.limb(root, point, Some(logs))?;
            }
            crowns.push(Attachment::single(point, 0));
        }
        Ok(crowns)
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "bounded relative line offsets use JVM float interpolation and integer floor"
    )]
    fn limb(&mut self, start: Pos, finish: Pos, logs: Option<Logs>) -> Result<bool, Error> {
        let delta: Pos = std::array::from_fn(|i| finish[i] - start[i]);
        let steps = delta[0].abs().max(delta[1].abs()).max(delta[2].abs());
        if steps == 0 {
            return Ok(true);
        }
        let slope = delta.map(|v| v as f32 / steps as f32);
        for n in 0..=steps {
            let at = std::array::from_fn(|i| start[i] + (0.5 + n as f32 * slope[i]).floor() as i32);
            if let Some(logs) = logs {
                self.log(at, logs.axis(at[0] - start[0], at[2] - start[2]))?;
            } else if !self.read(at)?.free() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "trunk heights and layers are small exact floats"
)]
fn branch_scale(height: i32, layer: i32) -> Option<f32> {
    let height = height as f32;
    let y = layer as f32;
    if y < height * 0.3 {
        return None;
    }
    let radius = height / 2.0;
    let dy = radius - y;
    Some((radius * radius - dy * dy).sqrt() * 0.5)
}
