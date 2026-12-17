//! World journal filesystem operations. Keep one durable marker until
//! cleanup of every rollback link and private draft has finished.
use super::{
    DIRECTORY, Error, Key, Ledger, Session, io_error,
    ledger::{MAGIC, MAX_BYTES},
    session,
};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

pub(super) const ACTIVE: &str = "active";
pub(super) const COMMITTED: &str = "committed";
const DRAFT: &str = "draft";

pub(super) fn mutate<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> Result<T, Error> {
    #[cfg(test)]
    super::tests::boundary(path)?;
    op().map_err(io_error(path))
}

pub(super) fn boundary(path: &Path) -> Result<(), Error> {
    #[cfg(test)]
    super::tests::boundary(path)?;
    if !session::present(path, false)? {
        return Err(Error::Changed(path.to_owned()));
    }
    Ok(())
}

pub(super) fn sync(dir: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        mutate(dir, || File::open(dir)?.sync_all())?;
    }
    Ok(())
}

pub(super) fn create(session: &Session) -> Result<(), Error> {
    let dir = session.root().join(DIRECTORY);
    if !session::present(&dir, true)? {
        mutate(&dir, || fs::create_dir(&dir))?;
    }
    sync(session.root())?;
    if fs::read_dir(&dir).map_err(io_error(&dir))?.next().is_some() {
        return Err(Error::Pending(dir));
    }
    Ok(())
}

fn marker(path: &Path) -> Result<Vec<u8>, Error> {
    session::check_file(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_error(path))?;
    if bytes.len() as u64 > MAX_BYTES || !bytes.starts_with(MAGIC) && !MAGIC.starts_with(&bytes) {
        return Err(Error::Invalid(path.to_owned()));
    }
    Ok(bytes)
}

fn read(path: &Path) -> Result<Ledger, Error> {
    Ledger::decode(&marker(path)?).ok_or_else(|| Error::Invalid(path.to_owned()))
}

pub(super) fn activate(dir: &Path, ledger: &Ledger) -> Result<(), Error> {
    let draft = dir.join(DRAFT);
    let active = dir.join(ACTIVE);
    let mut writer = mutate(&draft, || File::create_new(&draft))?;
    let bytes = ledger.encode();
    mutate(&draft, || writer.write_all(&bytes))?;
    mutate(&draft, || writer.flush())?;
    mutate(&draft, || writer.sync_all())?;
    drop(writer);
    if read(&draft)? != *ledger {
        return Err(Error::Invalid(draft));
    }
    if ledger.after.is_some() {
        let previous = read(&active)?;
        if previous.id != ledger.id
            || previous.plan != ledger.plan
            || previous.addition != ledger.addition
            || previous.after.is_some()
        {
            return Err(Error::Changed(active));
        }
    } else if session::present(&active, false)? {
        return Err(Error::Pending(active));
    }
    mutate(&active, || fs::rename(&draft, &active))?;
    sync(dir)
}

pub(super) fn commit(dir: &Path, ledger: &Ledger) -> Result<(), Error> {
    let active = dir.join(ACTIVE);
    let committed = dir.join(COMMITTED);
    if read(&active)? != *ledger || session::present(&committed, false)? {
        return Err(Error::Changed(active));
    }
    mutate(&committed, || fs::rename(&active, &committed))?;
    sync(dir)
}

#[derive(Debug)]
pub(super) struct Workspace {
    pub marker: Option<(&'static str, Ledger)>,
    pub backups: Vec<Key>,
    pub draft: bool,
    fresh: Vec<(std::path::PathBuf, Vec<std::path::PathBuf>)>,
}

impl Workspace {
    pub(super) fn read(dir: &Path) -> Result<Self, Error> {
        let mut result = Self {
            marker: None,
            backups: Vec::new(),
            draft: false,
            fresh: Vec::new(),
        };
        if !session::present(dir, true)? {
            return Ok(result);
        }
        let mut fresh = Vec::new();
        for item in fs::read_dir(dir).map_err(io_error(dir))? {
            let path = item.map_err(io_error(dir))?.path();
            let invalid = || Error::Invalid(path.clone());
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(invalid)?;
            if let Some(store) = super::STORES.into_iter().find(|s| s.directory() == name) {
                fresh.push((path, store));
                continue;
            }
            match name {
                ACTIVE | COMMITTED => {
                    if result.marker.is_some() {
                        return Err(invalid());
                    }
                    let ledger = read(&path)?;
                    let state = if name == ACTIVE { ACTIVE } else { COMMITTED };
                    if state == COMMITTED && ledger.after.is_none() {
                        return Err(invalid());
                    }
                    result.marker = Some((state, ledger));
                }
                DRAFT => {
                    marker(&path)?;
                    result.draft = true;
                }
                _ => {
                    let key = name
                        .strip_suffix(".old")
                        .and_then(|s| s.parse().ok())
                        .and_then(Key::new)
                        .ok_or_else(invalid)?;
                    if key.backup(dir) != path || !session::present(&path, false)? {
                        return Err(invalid());
                    }
                    result.backups.push(key);
                }
            }
        }
        let prepared = result
            .marker
            .as_ref()
            .is_some_and(|(_, ledger)| ledger.after.is_some());
        if (prepared && result.draft) || (!prepared && !result.backups.is_empty()) {
            return Err(Error::Invalid(dir.to_owned()));
        }
        for (path, store) in fresh {
            let Some((ACTIVE, ledger)) = &result.marker else {
                return Err(Error::Invalid(path));
            };
            let files = super::append::publish::scratch(&path, store, ledger)?;
            result.fresh.push((path, files));
        }
        Ok(result)
    }

    pub(super) fn cleanup(&self, dir: &Path) -> Result<(), Error> {
        for (folder, files) in &self.fresh {
            for path in files {
                mutate(path, || fs::remove_file(path))?;
            }
            mutate(folder, || fs::remove_dir(folder))?;
        }
        if self.draft {
            let path = dir.join(DRAFT);
            mutate(&path, || fs::remove_file(&path))?;
        }
        for key in &self.backups {
            let path = key.backup(dir);
            if session::present(&path, false)? {
                mutate(&path, || fs::remove_file(&path))?;
            }
        }
        sync(dir)?;
        if let Some((state, ledger)) = &self.marker {
            let path = dir.join(state);
            if read(&path)? != *ledger {
                return Err(Error::Changed(path));
            }
            mutate(&path, || fs::remove_file(&path))?;
            sync(dir)?;
        }
        Ok(())
    }
}
