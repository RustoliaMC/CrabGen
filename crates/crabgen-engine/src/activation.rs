//! Activation of fresh, unpublished Java 26.3 columns.
//!
//! The engine describes changes. The caller owns snapshots, schedules,
//! lights, retries and the single publication of every affected destination.
//! No scheduled tick executes here.

use crate::{Error, Operation, StateId, Support, World, activation_263};
pub use activation_263::{Change, Column, Kind, Plan, Tick, Transition};

/// Partial activation rules compiled from one world's block registry.
/// Share this immutable planner across workers of that same binding.
#[derive(Debug)]
pub struct Planner(activation_263::Rules);

impl World {
    /// Prepare the bounded activation subset once during host initialization.
    ///
    /// # Errors
    /// Rejects unsupported releases and inconsistent block registries.
    pub fn activation_planner(&self) -> Result<Planner, Error> {
        let operation = Operation::Activation;
        let support = self.capabilities().support(operation);
        if support == Support::Unsupported {
            return Err(Error::Unavailable {
                release: self.binding().profile.release,
                operation,
                support,
            });
        }
        Ok(Planner(activation_263::Rules::load(self.blocks())?))
    }
}

impl Planner {
    /// Replay one to nine distinct columns spanning at most 3 × 3 chunks.
    /// Supply the host's visit order, unmodified registry state IDs, existing
    /// queue keys and raw light from the same snapshot including the read
    /// border. Raw light is 0 through 15. Return `None` for a missing sample.
    /// Callbacks must be read-only. Coordinates are absolute blocks.
    ///
    /// Check current ownership of all read inputs before installing the
    /// returned changes, ticks and consumption of *all* supplied marks in
    /// one transaction. Discard everything on failure or stale demand.
    ///
    /// # Errors
    /// Returns [`Error::Activation`] for invalid or incomplete inputs or an
    /// unresolved transition. Use [`Error::required_destination`] when a
    /// callback needs another writable neighbor. No prefix is publishable.
    pub fn transition_window(
        &self,
        columns: &[Column<'_>],
        read: impl FnMut([i32; 3]) -> Option<StateId>,
        pending: impl FnMut(Kind, [i32; 3]) -> bool,
        raw_light: impl FnMut([i32; 3]) -> Option<u8>,
    ) -> Result<Transition, Error> {
        Ok(self
            .0
            .transition_window(columns, read, pending, raw_light)?)
    }
}
