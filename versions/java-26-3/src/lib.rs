//! Stock Java Edition 26.3 generation from verified local inputs.
//! Keep the biome stage at quart resolution. Jittered lookup occurs when
//! the terrain pass reads the neighboring quart volumes.

pub mod activation;
mod profile;
pub mod structures;
pub mod trial;

use crabgen_data::DataPack;
use crabgen_worldgen::terrain::{Error, Terrain};
pub use profile::PROFILE;

/// Prepare normal Overworld terrain with a 26.3 block registry.
///
/// # Errors
/// Fails for a mismatched release, missing reports or invalid resources.
pub fn overworld(data: &DataPack, seed: i64) -> Result<Terrain, Error> {
    if data.version() != PROFILE.release || data.data_version() != PROFILE.data_version {
        return Err(Error::Version {
            expected: PROFILE.release,
            actual: data.version(),
        });
    }
    Terrain::overworld(data, seed)
}
