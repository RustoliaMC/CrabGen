//! Bind the stock ocean ruin planner to the 26.4 template size cache.

use super::Error;
use crabgen_worldgen::ocean_ruin;
pub(super) use ocean_ruin::Ruin;

impl From<ocean_ruin::Error> for Error {
    fn from(value: ocean_ruin::Error) -> Self {
        match value {
            ocean_ruin::Error::Data(e) => Self::Data(e),
            ocean_ruin::Error::Config(id) => Self::Config(id),
            ocean_ruin::Error::Index(e) => Self::Index(e),
            ocean_ruin::Error::Template(e) => Self::Template(e),
            ocean_ruin::Error::Random(e) => Self::Random(e),
            ocean_ruin::Error::Chunk(at) => Self::Chunk(at),
        }
    }
}
