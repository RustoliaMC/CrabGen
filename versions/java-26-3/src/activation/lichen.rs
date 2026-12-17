//! Recheck only existing lichen attachments. A dry face can disappear when
//! its backing block is gone. An unrelated solid cannot add a new face.

use super::{Change, Error, Kind, Pass, Pos, SHAPES, StateId, Trace, add};

impl<R, P, T> Pass<'_, R, P, T>
where
    R: FnMut(Pos) -> Option<StateId>,
    P: FnMut(Kind, Pos) -> bool,
    T: Trace,
{
    pub(super) fn lichen(
        &mut self,
        pos: Pos,
        before: StateId,
        attached: u8,
        wet: bool,
    ) -> Result<(), Error> {
        let mut retained = attached;
        for (index, face) in SHAPES.into_iter().enumerate() {
            let at = add(pos, face);
            self.trace.read(at);
            let (id, neighbor) = self.lookup(at)?;
            if wet {
                self.schedule(Kind::Water, pos);
            }
            let bit = 1 << index;
            if attached & bit == 0 || neighbor.sturdy() {
                continue;
            }
            // The extra support is specific to the dry lichen probe.
            if !wet && Some(id) == self.rules.polished_tuff {
                continue;
            }
            if wet || id != self.rules.air {
                return Err(Error::Deferred(pos));
            }
            retained &= !bit;
        }
        if retained == attached {
            return Ok(());
        }
        let overlay = self.overlay.as_mut().ok_or(Error::Deferred(pos))?;
        let after = if retained == 0 {
            self.rules.air
        } else {
            self.rules.dry_lichen[usize::from(retained)].ok_or(Error::Registry)?
        };
        // The known-shape write applies once after all six reads. A duplicate
        // mark must observe the new state and cannot schedule another change.
        if overlay.replacements.insert(pos, after).is_some() {
            return Err(Error::Deferred(pos));
        }
        let change = Change {
            position: pos,
            before,
            after,
        };
        overlay.changes.push(change);
        self.trace.change(change);
        Ok(())
    }
}
