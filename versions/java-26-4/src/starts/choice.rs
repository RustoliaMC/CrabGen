//! Preserve the 26.4 error types around the shared retry stream.

use super::Error;
use crabgen_worldgen::{random::InvalidBound, starts};

#[derive(Debug)]
pub(crate) struct Choices<T>(starts::Choices<T>);

impl<T> Choices<T> {
    pub(crate) fn new(entries: Vec<(i32, T)>) -> Result<Self, Error> {
        starts::Choices::new(entries)
            .map(Self)
            .map_err(|e| match e {
                starts::Error::Data(err) => Error::Data(err),
                starts::Error::Field(key) => Error::Field(key),
            })
    }

    pub(crate) fn select<U>(
        &self,
        seed: i64,
        chunk: [i32; 2],
        attempt: impl FnMut(&T) -> Result<Option<U>, Error>,
    ) -> Result<Option<U>, Error> {
        self.try_select(seed, chunk, attempt)
    }

    pub(crate) fn try_select<U, E: From<InvalidBound>>(
        &self,
        seed: i64,
        chunk: [i32; 2],
        attempt: impl FnMut(&T) -> Result<Option<U>, E>,
    ) -> Result<Option<U>, E> {
        self.0.try_select(seed, chunk, attempt)
    }
}
