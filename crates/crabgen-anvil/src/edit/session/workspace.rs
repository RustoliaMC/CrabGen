//! The reserved sibling contains a permanent lock, two scratch directories
//! and at most one journal. Never recursively remove an unverified tree.
use super::{BACKUP, DONE, DRAFT, LOCK, STAGED, Session, UNDO, invalid};
use crate::{ChunkPos, Error, ErrorKind, RegionPos, fsops::mutate};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Clean,
    Staged,
    Undo,
    Done,
}

impl Session {
    pub(in crate::edit) fn acquire(path: &Path) -> Result<Self, Error> {
        let pos = RegionPos::parse(path)?;
        let path = std::path::absolute(path).map_err(|e| Error::io(path, None, e))?;
        let root = path.with_file_name(format!(".{}.crabgen", pos.file_name()));
        if !exists(&root, true)? {
            if !exists(&path, false)? {
                return Err(Error::io(&path, None, io::ErrorKind::NotFound.into()));
            }
            mutate(&root, None, || fs::create_dir(&root))?;
        }
        let lock = root.join(LOCK);
        let mut file = if exists(&lock, false)? {
            File::options()
                .read(true)
                .write(true)
                .open(&lock)
                .map_err(|e| Error::io(&lock, None, e))?
        } else {
            if !entries(&root)?.is_empty() {
                return Err(invalid(&root));
            }
            mutate(&lock, None, || File::create_new(&lock))?
        };
        file.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => Error::new(&lock, None, ErrorKind::Busy),
            TryLockError::Error(e) => Error::io(&lock, None, e),
        })?;
        let owner = format!("CrabGen Anvil 1\n{}\n", pos.file_name());
        let mut bytes = Vec::new();
        (&mut file)
            .take(owner.len() as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| Error::io(&lock, None, e))?;
        if bytes.is_empty() && entries(&root)? == [lock.clone()] {
            mutate(&lock, None, || file.write_all(owner.as_bytes()))?;
            mutate(&lock, None, || file.flush())?;
            mutate(&lock, None, || file.sync_all())?;
        } else if bytes != owner.as_bytes() {
            return Err(invalid(&lock));
        }
        sync(&root)?;
        let session = Self {
            path,
            root,
            pos,
            _lock: file,
        };
        sync(session.parent()?)?;
        Ok(session)
    }

    pub(super) fn phase(&self) -> Result<Phase, Error> {
        let mut phase = Phase::Clean;
        let mut decisions = 0;
        let mut backups = false;
        for path in entries(&self.root)? {
            match name(&path)? {
                LOCK => {
                    regular(&path)?;
                }
                key @ (STAGED | BACKUP) => {
                    backups |= key == BACKUP;
                    self.scratch(&path)?;
                    if phase == Phase::Clean {
                        phase = Phase::Staged;
                    }
                }
                key @ (DRAFT | UNDO | DONE) => {
                    regular(&path)?;
                    decisions += 1;
                    if decisions > 1 {
                        return Err(invalid(&path));
                    }
                    phase = match key {
                        UNDO => Phase::Undo,
                        DONE => Phase::Done,
                        _ => Phase::Staged,
                    };
                }
                _ => return Err(invalid(&path)),
            }
        }
        if backups && phase == Phase::Staged {
            return Err(invalid(&self.root));
        }
        Ok(phase)
    }

    fn scratch(&self, path: &Path) -> Result<Vec<PathBuf>, Error> {
        if !exists(path, true)? {
            return Ok(Vec::new());
        }
        let paths = entries(path)?;
        for file in &paths {
            regular(file)?;
            if name(file)? != self.pos.file_name() && !owned_sidecar(file, self.pos) {
                return Err(invalid(file));
            }
        }
        Ok(paths)
    }

    pub(super) fn cleanup(&self, decision: Option<&str>) -> Result<(), Error> {
        for dir in [STAGED, BACKUP] {
            let path = self.root.join(dir);
            if !exists(&path, true)? {
                continue;
            }
            for file in self.scratch(&path)? {
                mutate(&file, None, || fs::remove_file(&file))?;
            }
            mutate(&path, None, || fs::remove_dir(&path))?;
        }
        let draft = self.root.join(DRAFT);
        if exists(&draft, false)? {
            mutate(&draft, None, || fs::remove_file(&draft))?;
        }
        sync(&self.root)?;
        if let Some(decision) = decision {
            let path = self.root.join(decision);
            mutate(&path, None, || fs::remove_file(&path))?;
            sync(&self.root)?;
        }
        Ok(())
    }
}

fn owned_sidecar(path: &Path, pos: RegionPos) -> bool {
    let Some((x, z)) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("c."))
        .and_then(|name| name.strip_suffix(".mcc"))
        .and_then(|coords| coords.split_once('.'))
    else {
        return false;
    };
    let (Ok(x), Ok(z)) = (x.parse(), z.parse()) else {
        return false;
    };
    let chunk = ChunkPos::new(x, z);
    chunk.region() == pos && chunk.sidecar(path) == path
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let error = |e| Error::io(dir, None, e);
    fs::read_dir(dir)
        .map_err(error)?
        .map(|row| row.map(|entry| entry.path()).map_err(error))
        .collect()
}

fn name(path: &Path) -> Result<&str, Error> {
    path.file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| invalid(path))
}

fn exists(path: &Path, directory: bool) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(info) if directory && info.is_dir() => Ok(true),
        Ok(info) if !directory && info.is_file() => Ok(true),
        Ok(_) => Err(Error::new(path, None, ErrorKind::InvalidFile)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::io(path, None, e)),
    }
}

fn regular(path: &Path) -> Result<(), Error> {
    if !exists(path, false)? {
        return Err(invalid(path));
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn sync(path: &Path) -> Result<(), Error> {
    let directory = File::open(path).map_err(|e| Error::io(path, None, e))?;
    mutate(path, None, || directory.sync_all())
}

// std offers no portable Windows directory fsync. The process-interruption
// protocol still syncs each new file and journal before changing a live path.
#[cfg(not(unix))]
pub(super) fn sync(path: &Path) -> Result<(), Error> {
    if exists(path, true)? {
        Ok(())
    } else {
        Err(invalid(path))
    }
}
