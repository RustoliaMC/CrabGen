//! Cross-column activation on a bounded set of unpublished snapshots.

use super::{Error, Kind, Overlay, Pos, Rules, SHAPES, StateId, Trace, Transition, add};

/// One fresh chunk in host-supplied activation order.
#[derive(Debug, Clone, Copy)]
pub struct Column<'a> {
    /// Absolute chunk X and Z.
    pub chunk: [i32; 2],
    /// Sections −4 through 19 in insertion order, with duplicates retained.
    pub marks: &'a [Vec<u16>; 24],
}

impl Rules {
    /// Visit one to nine distinct columns fitting in a 3 × 3 square.
    ///
    /// The order of `columns` determines callback and tick request order.
    /// Supply immutable states, pending keys and raw light as for
    /// [`Self::transition_with_light`], including the one-block read border.
    /// A single private overlay makes earlier writes visible to later visits.
    /// Tick positions name the destination, which can differ from the source.
    /// Orders and attempt counts span the entire window. Recheck all input
    /// snapshots, then commit the changes, queues and mark consumption
    /// atomically across every column or retain all the original work.
    ///
    /// # Errors
    /// Returns [`Error::Window`] for invalid window geometry, the same input
    /// errors as [`Self::transition_with_light`], or [`Error::Destination`]
    /// when a bubble callback would cross beyond a supplied column. A caller
    /// may retry with that column if it can commit the entire expanded set.
    pub fn transition_window(
        &self,
        columns: &[Column<'_>],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
        raw_light: impl FnMut(Pos) -> Option<u8>,
    ) -> Result<Transition, Error> {
        self.window_trace(columns, read, pending, raw_light, &mut ())
    }

    pub(super) fn window_trace(
        &self,
        columns: &[Column<'_>],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
        mut raw_light: impl FnMut(Pos) -> Option<u8>,
        trace: &mut impl Trace,
    ) -> Result<Transition, Error> {
        if !(1..=9).contains(&columns.len()) {
            return Err(Error::Window);
        }
        let mut destinations: Vec<[i32; 2]> = Vec::with_capacity(columns.len());
        for column in columns {
            let [x, z] = column.chunk;
            if destinations
                .iter()
                .any(|&[a, b]| (x == a && z == b) || x.abs_diff(a) > 2 || z.abs_diff(b) > 2)
            {
                return Err(Error::Window);
            }
            destinations.push(column.chunk);
        }
        let overlay = Overlay {
            destinations,
            raw_light: Some(&mut raw_light),
            ..Overlay::default()
        };
        self.evaluate_columns(columns, read, pending, trace, Some(overlay))
    }
}

impl Overlay<'_> {
    pub(super) fn require_neighbors(&self, pos: Pos) -> Result<(), Error> {
        // The single-column API must never accept a boundary mutation.
        if self.destinations.is_empty() {
            return Err(Error::Deferred(pos));
        }
        for direction in SHAPES {
            let [x, _, z] = add(pos, direction);
            let chunk = [x >> 4, z >> 4];
            if !self.destinations.contains(&chunk) {
                return Err(Error::Destination(chunk));
            }
        }
        Ok(())
    }
}
