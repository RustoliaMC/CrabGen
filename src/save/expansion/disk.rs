//! Expansion owns a distinct checkpoint namespace. No supplied filenames,
//! traversal cursors or mutable history records are accepted on recovery.
use super::{
    Error, Session, io_error,
    record::{MAGIC, State},
    session,
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const DIR: &str = ".crabgen-expansion";
const ACTIVE: &str = "active";
const DRAFT: &str = "draft";
const HISTORY: &str = "history";
const LIMIT: u64 = 1024;

fn sync(path: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        File::open(path)
            .and_then(|file| file.sync_all())
            .map_err(io_error(path))?;
    }
    Ok(())
}

pub(super) fn pending(root: &Path) -> Result<bool, Error> {
    let dir = root.join(DIR);
    if !session::present(&dir, true)? {
        return Ok(false);
    }
    let mut result = false;
    for entry in fs::read_dir(&dir).map_err(io_error(&dir))? {
        let path = entry.map_err(io_error(&dir))?.path();
        match path.file_name().and_then(|name| name.to_str()) {
            Some(HISTORY) => {
                session::check_file(&path, true)?;
            }
            Some(ACTIVE | DRAFT) => {
                session::check_file(&path, false)?;
                result = true;
            }
            _ => return Err(Error::Invalid(path)),
        }
    }
    Ok(result)
}

pub(super) fn initialize(session: &Session) -> Result<(), Error> {
    session.revalidate()?;
    let root = session.root();
    if pending(root)? {
        return Err(Error::Conflict(root.to_owned()));
    }
    let dir = root.join(DIR);
    for path in [&dir, &dir.join(HISTORY)] {
        if !session::present(path, true)? {
            fs::create_dir(path).map_err(io_error(path))?;
        }
    }
    sync(&dir)?;
    sync(root)
}

fn bytes(path: &Path) -> Result<Vec<u8>, Error> {
    session::check_file(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(io_error(path))?;
    if bytes.len() as u64 > LIMIT || (!bytes.starts_with(MAGIC) && !MAGIC.starts_with(&bytes)) {
        return Err(Error::Invalid(path.to_owned()));
    }
    Ok(bytes)
}

fn read(path: &Path) -> Result<State, Error> {
    State::decode(&bytes(path)?).ok_or_else(|| Error::Invalid(path.to_owned()))
}

pub(super) fn active(root: &Path) -> Result<Option<State>, Error> {
    if !pending(root)? {
        return Ok(None);
    }
    let path = root.join(DIR).join(ACTIVE);
    if session::present(&path, false)? {
        return read(&path).map(Some);
    }
    Ok(None)
}

pub(super) fn discard(root: &Path) -> Result<(), Error> {
    let dir = root.join(DIR);
    let path = dir.join(DRAFT);
    if session::present(&dir, true)? && session::present(&path, false)? {
        bytes(&path)?;
        fs::remove_file(&path).map_err(io_error(&path))?;
        sync(&dir)?;
    }
    Ok(())
}

fn install(root: &Path, destination: &Path, state: &State) -> Result<(), Error> {
    let dir = root.join(DIR);
    let draft = dir.join(DRAFT);
    let mut file = File::create_new(&draft).map_err(io_error(&draft))?;
    file.write_all(&state.encode())
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(io_error(&draft))?;
    drop(file);
    if read(&draft)? != *state {
        return Err(Error::Invalid(draft));
    }
    #[cfg(test)]
    super::tests::boundary(destination)?;
    fs::rename(&draft, destination).map_err(io_error(destination))?;
    if let Some(parent) = destination.parent().filter(|&path| path != dir) {
        sync(parent)?;
    }
    sync(&dir)
}

pub(super) fn publish(
    session: &Session,
    previous: Option<&State>,
    state: &State,
) -> Result<(), Error> {
    state.verify(session)?;
    let root = session.root();
    if active(root)?.as_ref() != previous {
        return Err(Error::Conflict(root.to_owned()));
    }
    install(root, &root.join(DIR).join(ACTIVE), state)
}

fn path(root: &Path, id: [u8; 16]) -> Result<PathBuf, Error> {
    let history = root.join(DIR).join(HISTORY);
    session::check_file(&history, true)?;
    Ok(history.join(format!("{:032x}.receipt", u128::from_be_bytes(id))))
}

pub(super) fn history(session: &Session, state: &State) -> Result<(), Error> {
    let root = session.root();
    let path = path(root, state.ticket.id)?;
    if session::present(&path, false)? {
        if read(&path)? != *state {
            return Err(Error::Invalid(path));
        }
        return Ok(());
    }
    install(root, &path, state)
}

pub(super) fn verify_history(root: &Path, state: &State) -> Result<(), Error> {
    if let Some(last) = &state.progress.last {
        let path = path(root, last.id)?;
        let saved = read(&path)?;
        if saved.world != state.world
            || saved.progress.input != state.progress.input
            || saved.progress.token != state.progress.token
            || saved.progress.completed > state.progress.completed
            || saved.progress.last.as_ref() != Some(last)
            || !saved.ticket.matches(last)
        {
            return Err(Error::Invalid(path));
        }
    }
    Ok(())
}

pub(super) fn retire(session: &Session, state: &State) -> Result<(), Error> {
    state.verify(session)?;
    let root = session.root();
    if active(root)?.as_ref() != Some(state) {
        return Err(Error::Conflict(root.to_owned()));
    }
    verify_history(root, state)?;
    let dir = root.join(DIR);
    let active = dir.join(ACTIVE);
    fs::remove_file(&active).map_err(io_error(&active))?;
    sync(&dir)
}
