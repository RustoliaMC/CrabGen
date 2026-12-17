//! Route mutating filesystem boundaries through one testable adapter.
use crate::{ChunkPos, Error};
use std::{io, path::Path};

pub(crate) fn mutate<T>(
    path: &Path,
    pos: Option<ChunkPos>,
    action: impl FnOnce() -> io::Result<T>,
) -> Result<T, Error> {
    #[cfg(test)]
    injection::boundary(path).map_err(|error| Error::io(path, pos, error))?;
    action().map_err(|error| Error::io(path, pos, error))
}

#[cfg(test)]
pub(crate) mod injection {
    use std::{cell::Cell, io, path::Path};

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
        static STOP: Cell<usize> = const { Cell::new(0) };
        static NAME: Cell<Option<&'static str>> = const { Cell::new(None) };
    }

    pub(super) fn boundary(path: &Path) -> io::Result<()> {
        let count = COUNT.get() + 1;
        COUNT.set(count);
        if STOP.get() == count || NAME.get().is_some_and(|name| path.ends_with(name)) {
            Err(io::Error::other("injected filesystem interruption"))
        } else {
            Ok(())
        }
    }

    pub(crate) fn before<T>(file: &'static str, action: impl FnOnce() -> T) -> T {
        NAME.set(Some(file));
        let result = action();
        NAME.set(None);
        result
    }

    pub(crate) fn run<T>(stop: usize, action: impl FnOnce() -> T) -> (T, usize) {
        COUNT.set(0);
        STOP.set(stop);
        let value = action();
        STOP.set(0);
        (value, COUNT.get())
    }
}
