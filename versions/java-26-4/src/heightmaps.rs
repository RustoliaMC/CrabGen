//! Heightmaps shared with the Overworld terrain kernels.

mod maps256;
use crabgen_data::blocks::StateId;
pub use crabgen_worldgen::heightmaps::*;
pub(crate) use maps256::Maps256;
