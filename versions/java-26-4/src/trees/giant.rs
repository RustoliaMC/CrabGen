//! Giant conifers and jungle trees share a four-log stem and the
//! circular row test. Branch placement and crown profiles differ.

use super::{Attempt, Error, Pos, RandomSource, StateId, Tree, TreeWorld, trunk::Attachment, up};
use crate::carvers;

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn giant(
        &mut self,
        at: Pos,
        height: i32,
        log: StateId,
        jungle: bool,
    ) -> Result<Vec<Attachment>, Error> {
        let [x, y, z] = at;
        for dy in 0..height {
            self.log(up(at, dy), log)?;
            if dy < height - 1 {
                for [dx, dz] in [[1, 0], [1, 1], [0, 1]] {
                    self.log([x + dx, y + dy, z + dz], log)?;
                }
            }
        }
        let mut crowns = vec![Attachment {
            center: up(at, height),
            extra: 0,
            double: true,
        }];
        if jungle {
            let mut level = height - 2 - self.random.next_int_bound(4)?;
            while level > height / 2 {
                let tip = self.jungle_branch(up(at, level), log)?;
                crowns.push(Attachment::single(tip, -2));
                level -= 2 + self.random.next_int_bound(4)?;
            }
        }
        Ok(crowns)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java truncates the single precision offsets of each branch block"
    )]
    fn jungle_branch(&mut self, [x, y, z]: Pos, log: StateId) -> Result<Pos, Error> {
        let angle = self.random.next_float() * std::f32::consts::TAU;
        let (dx, dz) = (carvers::cos(angle), carvers::sin(angle));
        let mut tip = [x, y, z];
        for i in 0_i16..5 {
            tip[0] = x + (1.5 + dx * f32::from(i)) as i32;
            tip[2] = z + (1.5 + dz * f32::from(i)) as i32;
            self.log(up(tip, i32::from(i) / 2 - 3), log)?;
        }
        Ok(tip)
    }

    pub(super) fn jungle_crown(
        &mut self,
        tree: &Tree,
        at: Attachment,
        height: i32,
        radius: i32,
        offset: i32,
    ) -> Result<(), Error> {
        let height = if at.double {
            height
        } else {
            1 + self.random.next_int_bound(2)?
        };
        for dy in (offset - height..=offset).rev() {
            self.giant_row(
                tree,
                up(at.center, dy),
                radius + at.extra + 1 - dy,
                at.double,
            )?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "the stock giant pine uses float ratios for small positive crown heights"
    )]
    pub(super) fn conifer_crown(
        &mut self,
        tree: &Tree,
        at: Attachment,
        height: i32,
        radius: i32,
        offset: i32,
    ) -> Result<(), Error> {
        let mut prev = 0;
        for dy in offset - height..=offset {
            let level = up(at.center, dy);
            let width = radius + at.extra + ((-dy as f32 / height as f32) * 3.5).floor() as i32;
            let widen = dy < 0 && width == prev && level[1] & 1 == 0;
            self.giant_row(tree, level, width + i32::from(widen), at.double)?;
            prev = width;
        }
        Ok(())
    }

    fn giant_row(
        &mut self,
        tree: &Tree,
        [x, y, z]: Pos,
        radius: i32,
        double: bool,
    ) -> Result<(), Error> {
        let extra = i32::from(double);
        let distance = |d: i32| d.abs().min((d - extra).abs());
        for dx in -radius..=radius + extra {
            let dist_x = distance(dx);
            for dz in -radius..=radius + extra {
                let dist_z = distance(dz);
                if dist_x + dist_z < 7 && dist_x * dist_x + dist_z * dist_z <= radius * radius {
                    self.leaf(tree, [x + dx, y, z + dz])?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn podzol(&mut self, logs: &[Pos], id: StateId) -> Result<(), Error> {
        let Some(&[_, base, _]) = logs.first() else {
            return Ok(());
        };
        for &[x, y, z] in logs.iter().take_while(|at| at[1] == base) {
            for [dx, dz] in [[-1, -1], [2, -1], [-1, 2], [2, 2]] {
                self.patch([x + dx, y, z + dz], id)?;
            }
            for _ in 0..5 {
                let index = self.random.next_int_bound(64)?;
                let dx = index % 8;
                let dz = index / 8;
                if dx == 0 || dx == 7 || dz == 0 || dz == 7 {
                    self.patch([x - 3 + dx, y, z - 3 + dz], id)?;
                }
            }
        }
        Ok(())
    }

    fn patch(&mut self, [x, y, z]: Pos, id: StateId) -> Result<(), Error> {
        for dx in -2_i32..=2 {
            for dz in -2_i32..=2 {
                if dx.abs() == 2 && dz.abs() == 2 {
                    continue;
                }
                for dy in (-3..=2).rev() {
                    let pos = [x + dx, y + dy, z + dz];
                    let block = self.read(pos)?;
                    if block.podzol_space() {
                        self.extras.push(pos);
                        self.world.set_tree_block(pos, id, 19)?;
                        break;
                    }
                    if dy < 0 && !block.air() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
