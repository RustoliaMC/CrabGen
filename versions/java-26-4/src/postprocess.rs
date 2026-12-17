//! Generic post-processing marks for accepted 26.4 feature writes.
//!
//! Apply to region writes even when a block keeps its previous state. Direct
//! chunk writes, terrain events, explicit feature marks and scheduled ticks
//! use separate paths. Append each returned target in call order.

use crabgen_data::blocks::{BlockRegistry, Error, StateId};

/// Block update flag that suppresses the generic region post-process check.
pub const UPDATE_KNOWN_SHAPE: i32 = 16;

/// The only 26.4 states with a generic post-processing target have no
/// properties. Resolve the four IDs once per registry.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    at_write: [StateId; 2],
    above: [StateId; 2],
}

impl Rules {
    /// Bind the post-processing targets to the verified block report.
    ///
    /// # Errors
    ///
    /// Returns a registry error if a required block is absent.
    pub fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let id = |name| blocks.state_id(name, std::iter::empty::<(&str, &str)>());
        Ok(Self {
            at_write: [id("brown_mushroom")?, id("red_mushroom")?],
            above: [id("soul_sand")?, id("magma_block")?],
        })
    }

    /// Return the mark retained by a normal Overworld protochunk for an
    /// accepted region write. Supply the new validated state, actual update
    /// flags and absolute block X, Y, Z. No stock rule reads neighboring cells.
    #[must_use]
    pub fn target(&self, [x, y, z]: [i32; 3], state: StateId, flags: i32) -> Option<[i32; 3]> {
        if flags & UPDATE_KNOWN_SHAPE != 0 || !(-64..320).contains(&y) {
            return None;
        }
        if self.at_write.contains(&state) {
            Some([x, y, z])
        } else if y < 319 && self.above.contains(&state) {
            Some([x, y + 1, z])
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
