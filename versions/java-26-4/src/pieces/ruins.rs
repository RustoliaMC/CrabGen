//! Bind the stock ocean ruin planner to the 26.4 template size cache.

use super::{Error, Layout};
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

impl Layout<'_> {
    pub(super) fn ruins(&mut self, settings: &Ruin) -> Result<(), Error> {
        let [x, _, z] = self.origin;
        let start = settings.generate(&mut self.random, [x >> 4, z >> 4], |path| {
            self.source.sizes.get(path).copied()
        })?;
        self.bounds = Some(start.bounds());
        self.children = start.children();
        Ok(())
    }
}
