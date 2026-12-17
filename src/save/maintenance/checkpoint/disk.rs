//! Only the active marker and private draft are mutable. History files
//! are installed once and can be checked again when replaying a receipt.
use super::{Checkpoint, Error, Session, io_error, record::MAGIC, session};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const DIR: &str = ".crabgen-maintenance";
const HISTORY: &str = "history";
const ACTIVE: &str = "active";
const DRAFT: &str = "draft";
const LIMIT: u64 = 512;

fn sync(path: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        File::open(path)
            .and_then(|f| f.sync_all())
            .map_err(io_error(path))?;
    }
    Ok(())
}

pub(super) fn pending(root: &Path) -> Result<bool, Error> {
    let dir = root.join(DIR);
    if !session::present(&dir, true)? {
        return Ok(false);
    }
    let mut unfinished = false;
    for entry in fs::read_dir(&dir).map_err(io_error(&dir))? {
        let path = entry.map_err(io_error(&dir))?.path();
        match path.file_name().and_then(|s| s.to_str()) {
            Some(HISTORY) => {
                session::check_file(&path, true)?;
            }
            Some(ACTIVE | DRAFT) => {
                session::check_file(&path, false)?;
                unfinished = true;
            }
            _ => return Err(Error::Invalid(path)),
        }
    }
    Ok(unfinished)
}

pub(super) fn create(session: &Session) -> Result<(), Error> {
    session.revalidate()?;
    let root = session.root();
    if pending(root)? {
        return Err(Error::Pending(root.to_owned()));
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

fn contents(path: &Path) -> Result<Vec<u8>, Error> {
    session::check_file(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(io_error(path))?;
    if bytes.len() as u64 > LIMIT || (!bytes.starts_with(MAGIC) && !MAGIC.starts_with(&bytes)) {
        return Err(Error::Invalid(path.to_owned()));
    }
    Ok(bytes)
}

pub(super) fn read(root: &Path) -> Result<Option<Checkpoint>, Error> {
    if !pending(root)? {
        return Ok(None);
    }
    let path = root.join(DIR).join(ACTIVE);
    if !session::present(&path, false)? {
        return Ok(None);
    }
    let bytes = contents(&path)?;
    Checkpoint::decode(&bytes)
        .map(Some)
        .ok_or(Error::Invalid(path))
}

pub(super) fn discard_draft(root: &Path) -> Result<(), Error> {
    let dir = root.join(DIR);
    let path = dir.join(DRAFT);
    if session::present(&dir, true)? && session::present(&path, false)? {
        contents(&path)?;
        fs::remove_file(&path).map_err(io_error(&path))?;
        sync(&dir)?;
    }
    Ok(())
}

fn install(dir: &Path, target: &Path, bytes: &[u8]) -> Result<(), Error> {
    let draft = dir.join(DRAFT);
    let mut file = File::create_new(&draft).map_err(io_error(&draft))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(io_error(&draft))?;
    drop(file);
    if contents(&draft)? != bytes {
        return Err(Error::Invalid(draft));
    }
    #[cfg(test)]
    crate::save::maintenance::tests::before_install(target)?;
    fs::rename(&draft, target).map_err(io_error(target))?;
    if let Some(parent) = target.parent().filter(|&p| p != dir) {
        sync(parent)?;
    }
    sync(dir)
}

pub(super) fn publish(
    session: &Session,
    previous: Option<&Checkpoint>,
    state: &Checkpoint,
) -> Result<(), Error> {
    state.verify_world(session)?;
    let dir = session.root().join(DIR);
    if read(session.root())?.as_ref() != previous {
        return Err(Error::Invalid(dir));
    }
    install(&dir, &dir.join(ACTIVE), &state.encode())
}

fn history_path(root: &Path, id: [u8; 16]) -> PathBuf {
    root.join(DIR)
        .join(HISTORY)
        .join(format!("{:032x}.receipt", u128::from_be_bytes(id)))
}

pub(super) fn history(session: &Session, id: [u8; 16], bytes: &[u8]) -> Result<(), Error> {
    let root = session.root();
    if !pending(root)? {
        return Err(Error::Invalid(root.to_owned()));
    }
    let dir = root.join(DIR);
    session::check_file(&dir.join(HISTORY), true)?;
    let path = history_path(root, id);
    if session::present(&path, false)? {
        if contents(&path)? != bytes {
            return Err(Error::Invalid(path));
        }
        return Ok(());
    }
    install(&dir, &path, bytes)
}

pub(super) fn verify_history(root: &Path, state: &Checkpoint) -> Result<(), Error> {
    if let Some(id) = state.last {
        session::check_file(&root.join(DIR).join(HISTORY), true)?;
        let path = history_path(root, id);
        if !state.matches_history(&contents(&path)?) {
            return Err(Error::Invalid(path));
        }
    }
    Ok(())
}

pub(super) fn retire(session: &Session, state: &Checkpoint) -> Result<(), Error> {
    state.verify_world(session)?;
    let dir = session.root().join(DIR);
    if read(session.root())?.as_ref() != Some(state) {
        return Err(Error::Invalid(dir));
    }
    verify_history(session.root(), state)?;
    let active = dir.join(ACTIVE);
    fs::remove_file(&active).map_err(io_error(&active))?;
    sync(&dir)
}
