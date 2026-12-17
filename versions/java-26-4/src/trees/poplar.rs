//! Poplar crowns alternate two rounded quadrants with two clipped ones.
//! Branch logs added during foliage placement use the foliage setter.

use super::{
    Attempt, Error, Leaves, Logs, Pos, RandomSource, Size, Tree, TreeWorld, decorators::shuffle,
    trunk::Attachment, up,
};

#[derive(Debug, Clone, Copy)]
struct Crown {
    height: i32,
    radius: i32,
    hole: f32,
    diagonal: bool,
}

impl Crown {
    fn partial(self, dy: i32) -> bool {
        dy == self.height - 1 || dy == self.height - 2
    }

    fn contains(self, [dx, dy, dz]: Pos, width: i32, cut: i32) -> bool {
        let diagonal = dx != 0 && dz != 0 && ((dx.signum() == dz.signum()) == self.diagonal);
        let adjustment = if diagonal {
            1
        } else {
            -i32::from(self.partial(dy))
        };
        dx.abs() + dz.abs() <= width + adjustment - cut
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn poplar(
        &mut self,
        at: Pos,
        height: i32,
        logs: Logs,
        above: Size,
        branches: Size,
    ) -> Result<Vec<Attachment>, Error> {
        let crown = height - above.sample(self.random)?;
        for dy in 0..height {
            let [x, y, z] = up(at, dy);
            self.log([x, y, z], logs.vertical())?;
            // A full six-direction shuffle happens even on a level where
            // the trunk will not branch. Only then filter vertical moves.
            let mut sides = [
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
                [-1, 0, 0],
                [1, 0, 0],
            ];
            shuffle(self.random, &mut sides)?;
            if dy == crown - 1 {
                let count = branches.sample(self.random)?.cast_unsigned() as usize;
                for [dx, _, dz] in sides.into_iter().filter(|d| d[1] == 0).take(count) {
                    self.log([x + dx, y, z + dz], logs.axis(dx, dz))?;
                }
            }
        }
        Ok(vec![Attachment::single(up(at, crown), 0)])
    }

    pub(super) fn poplar_crown(
        &mut self,
        tree: &Tree,
        center: Pos,
        height: i32,
        radius: i32,
        hole: f32,
    ) -> Result<(), Error> {
        let crown = Crown {
            height,
            radius,
            hole,
            diagonal: self.random.next_bool(),
        };
        self.poplar_row(tree, center, crown, radius - 2, height - 1)?;
        self.poplar_row(tree, center, crown, radius - 1, height - 2)?;
        self.poplar_row(tree, center, crown, radius - 1, height - 3)?;
        for dy in (1..=height - 4).rev() {
            self.poplar_row(tree, center, crown, radius, dy)?;
        }
        self.poplar_logs(tree, center, crown)?;
        self.poplar_row(tree, center, crown, radius - 1, 0)?;
        self.poplar_row(tree, center, crown, (radius - 2).clamp(1, 2), -1)
    }

    fn poplar_row(
        &mut self,
        tree: &Tree,
        [x, y, z]: Pos,
        crown: Crown,
        width: i32,
        dy: i32,
    ) -> Result<(), Error> {
        for dx in -width..=width {
            for dz in -width..=width {
                if crown.partial(dy) && (dx.abs() == width || dz.abs() == width) {
                    continue;
                }
                let cut = i32::from(self.random.next_float() <= crown.hole);
                if crown.contains([dx, dy, dz], width, cut) {
                    self.leaf(tree, [x + dx, y + dy, z + dz])?;
                }
            }
        }
        Ok(())
    }

    fn poplar_logs(&mut self, tree: &Tree, [x, y, z]: Pos, crown: Crown) -> Result<(), Error> {
        let Leaves::Fixed(leaves) = tree.leaves else {
            return Err(Error::Field("poplar leaf provider"));
        };
        let dy = crown.height - 4;
        let width = crown.radius;
        for dx in -width..=width {
            for dz in -width..=width {
                let axis = (dz == 0 && width - dx.abs() >= 4) || (dx == 0 && width - dz.abs() >= 4);
                if !axis || !crown.contains([dx, dy, dz], width, 2) {
                    continue;
                }
                let pos = [x + dx, y + dy, z + dz];
                if self.world.block(pos).ok_or(Error::Read(pos))? == leaves[0] {
                    self.foliage.push(pos);
                    let log = if dz == 0 {
                        tree.logs.axis(1, 0)
                    } else {
                        tree.logs.axis(0, 1)
                    };
                    self.world.set_tree_block(pos, log, 19)?;
                }
            }
        }
        Ok(())
    }
}
