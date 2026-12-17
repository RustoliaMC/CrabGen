//! Small overlay for downward bubble columns over magma. Only validated
//! source water may change. Neighbor callbacks see earlier writes.

use super::{Cell, DOWN, Error, Kind, Pass, Plan, Pos, Rules, SHAPES, StateId, Trace, UP, add};
use std::collections::BTreeSet;

/// One source water replacement, in vanilla visit and vertical order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// Absolute block position in the target chunk.
    pub position: Pos,
    /// Required previous state in the bound registry.
    pub before: StateId,
    /// Replacement state in the same registry.
    pub after: StateId,
}

/// Complete candidate for an atomic, pre-publication update to one chunk.
/// Apply the state changes and both queues together or keep the original
/// chunk and all its marks. No client notifications have been sent.
#[derive(Debug, Default, PartialEq, Eq)]
#[must_use]
pub struct Transition {
    /// Ordered source water replacements.
    pub changes: Vec<Change>,
    /// Includes scheduling requests from callbacks on neighboring blocks.
    pub queues: Plan,
}

#[derive(Default)]
pub(super) struct Columns {
    pub(super) written: BTreeSet<Pos>,
    pub(super) changes: Vec<Change>,
}

impl Rules {
    /// Plan a complete activation including confined source water over magma.
    /// The lookup and queue callbacks have the same contract as [`Self::plan`].
    /// Hold the original state snapshot until all changes and ticks are
    /// validated. Each callback may read earlier changes through a private
    /// overlay. Every scheduled tick stays inside the target chunk.
    ///
    /// # Errors
    /// Returns the input errors of [`Self::plan`]. Defers changes on a chunk
    /// edge, unsupported callbacks and unverified vertical continuations.
    pub fn transition(
        &self,
        chunk: [i32; 2],
        marks: &[Vec<u16>; 24],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
    ) -> Result<Transition, Error> {
        self.evaluate(
            chunk,
            marks,
            read,
            pending,
            &mut (),
            Some(Columns::default()),
        )
    }
}

impl<R, P, T> Pass<'_, R, P, T>
where
    R: FnMut(Pos) -> Option<StateId>,
    P: FnMut(Kind, Pos) -> bool,
    T: Trace,
{
    pub(super) fn drag(&mut self, mut pos: Pos, water: StateId) -> Result<(), Error> {
        if [pos[0], pos[2]]
            .into_iter()
            .any(|v| matches!(v & 15, 0 | 15))
        {
            return Err(Error::Deferred(pos));
        }
        loop {
            let columns = self.bubbles.as_mut().ok_or(Error::Deferred(pos))?;
            if !(-63..319).contains(&pos[1]) || !columns.written.insert(pos) {
                return Err(Error::Deferred(pos));
            }
            let change = Change {
                position: pos,
                before: water,
                after: self.rules.dragging,
            };
            columns.changes.push(change);
            self.trace.write(pos, change.after);
            self.trace.change(change);
            self.notify(pos)?;
            pos = add(pos, UP);
            match self.neighbor(pos)? {
                Cell::Source => {}
                Cell::Solid | Cell::Air => return Ok(()),
                _ => return Err(Error::Deferred(pos)),
            }
        }
    }

    fn notify(&mut self, source: Pos) -> Result<(), Error> {
        for (index, face) in SHAPES.into_iter().enumerate() {
            let at = add(source, face);
            self.trace.read(at);
            let (id, cell) = self.lookup(at)?;
            // The receiver faces back toward the changed block.
            self.trace.callback(at, id, index ^ 1);
            match cell {
                Cell::Source => self.schedule(Kind::Water, at),
                Cell::Dragging if face != UP => {
                    if !matches!(self.neighbor(add(at, DOWN))?, Cell::Magma | Cell::Dragging) {
                        return Err(Error::Deferred(at));
                    }
                    self.schedule(Kind::Water, at);
                }
                Cell::Magma if face == DOWN => {}
                Cell::Air | Cell::Solid => {}
                _ => return Err(Error::Deferred(at)),
            }
        }
        Ok(())
    }
}
