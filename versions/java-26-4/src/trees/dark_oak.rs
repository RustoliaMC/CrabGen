//! Dark oak bends its central trunk independently of the hanging side logs.

use super::{
    Attempt, Error, Pos, RandomSource, StateId, Tree, TreeWorld,
    trunk::{self, Attachment},
};

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn dark_oak(
        &mut self,
        [x, y, z]: Pos,
        height: i32,
        log: StateId,
    ) -> Result<Vec<Attachment>, Error> {
        let [step_x, step_z] = trunk::direction(self.random)?;
        let bend = height - self.random.next_int_bound(4)?;
        let steps = 2 - self.random.next_int_bound(3)?;
        let (mut cx, mut cz) = (x, z);
        for dy in 0..height {
            if (bend..bend + steps).contains(&dy) {
                cx += step_x;
                cz += step_z;
            }
            let at = [cx, y + dy, cz];
            let center = self.read(at)?;
            if center.air() || center.leaf() {
                for pos in square(at) {
                    self.log(pos, log)?;
                }
            }
        }
        let top = y + height - 1;
        let mut crowns = vec![Attachment {
            center: [cx, top, cz],
            extra: 0,
            double: true,
        }];
        // The side positions are anchored at the original trunk. The game
        // still adds an attachment when a side log cannot replace its cell.
        for dx in -1..=2 {
            for dz in -1..=2 {
                if ((0..=1).contains(&dx) && (0..=1).contains(&dz))
                    || self.random.next_int_bound(3)? != 0
                {
                    continue;
                }
                let length = self.random.next_int_bound(3)? + 2;
                for dy in 1..=length {
                    self.log([x + dx, top - dy, z + dz], log)?;
                }
                crowns.push(Attachment::single([x + dx, top, z + dz], 0));
            }
        }
        Ok(crowns)
    }

    pub(super) fn dark_crown(
        &mut self,
        tree: &Tree,
        top: Pos,
        radius: i32,
        double: bool,
    ) -> Result<(), Error> {
        self.dark_row(tree, top, radius + 2, -1, double)?;
        if double {
            self.dark_row(tree, top, radius + 3, 0, true)?;
            self.dark_row(tree, top, radius + 2, 1, true)?;
            if self.random.next_bool() {
                self.dark_row(tree, top, radius, 2, true)?;
            }
        } else {
            self.dark_row(tree, top, radius + 1, 0, false)?;
        }
        Ok(())
    }

    fn dark_row(
        &mut self,
        tree: &Tree,
        [x, y, z]: Pos,
        r: i32,
        dy: i32,
        double: bool,
    ) -> Result<(), Error> {
        let extra = i32::from(double);
        let distance = |d: i32| d.abs().min((d - extra).abs());
        let corner = |d: i32| d == -r || d >= r;
        for dx in -r..=r + extra {
            for dz in -r..=r + extra {
                // The widest row uses signed offsets before the double-
                // trunk distance transform. Its east and south cutouts
                // each cover the two outermost positions.
                let skip = match dy {
                    -1 if !double => dx.abs() == r && dz.abs() == r,
                    0 if double => corner(dx) && corner(dz),
                    1 => distance(dx) + distance(dz) > r * 2 - 2,
                    _ => false,
                };
                if !skip {
                    self.leaf(tree, [x + dx, y + dy, z + dz])?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn square([x, y, z]: Pos) -> [Pos; 4] {
    [[x, y, z], [x + 1, y, z], [x, y, z + 1], [x + 1, y, z + 1]]
}
