//! Lock ownership and the single-region decision protocol.
mod workspace;

use super::{
    Recovery,
    identity::{self, MAIN, Target},
    journal::{Journal, invalid},
};
use crate::{Error, ErrorKind, RegionPos, RegionWriter, fsops::mutate};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use workspace::{Phase, sync};

const STAGED: &str = "staged";
const BACKUP: &str = "backup";
const DRAFT: &str = "draft";
const UNDO: &str = "undo";
const DONE: &str = "done";
const LOCK: &str = "lock";

#[derive(Debug)]
pub(super) struct Session {
    pub path: PathBuf,
    root: PathBuf,
    pos: RegionPos,
    // Hold a stable inode through publication and cleanup. Unlinking the
    // lock at release could let two editors lock different files.
    _lock: File,
}

impl Session {
    pub(super) fn require_clean(&self) -> Result<(), Error> {
        if self.phase()? == Phase::Clean {
            return Ok(());
        }
        Err(Error::new(&self.path, None, ErrorKind::RecoveryRequired))
    }

    pub(super) fn staged_path(&self) -> PathBuf {
        self.root.join(STAGED).join(self.pos.file_name())
    }

    pub(super) fn create_writer(&self) -> Result<RegionWriter, Error> {
        let dir = self.root.join(STAGED);
        mutate(&dir, None, || fs::create_dir(&dir))?;
        RegionWriter::create(self.staged_path())
    }

    fn live(&self, slot: u16) -> Target {
        Target::new(&self.path, self.pos, slot)
    }

    fn backup(&self, slot: u16) -> Target {
        Target::new(
            &self.root.join(BACKUP).join(self.pos.file_name()),
            self.pos,
            slot,
        )
    }

    fn back_up(&self, journal: &Journal) -> Result<(), Error> {
        let dir = self.root.join(BACKUP);
        mutate(&dir, None, || fs::create_dir(&dir))?;
        for slot in journal.changed() {
            if let Some(&old) = journal.old.get(&slot) {
                let file = self.live(slot);
                let backup = self.backup(slot);
                mutate(&backup.path, backup.pos, || {
                    fs::hard_link(&file.path, &backup.path)
                })?;
                backup.check(Some(old))?;
            }
        }
        sync(&dir)
    }

    fn rename_marker(&self, old: &str, new: &str) -> Result<(), Error> {
        let from = self.root.join(old);
        let to = self.root.join(new);
        if to.try_exists().map_err(|e| Error::io(&to, None, e))? {
            return Err(invalid(&to));
        }
        mutate(&from, None, || fs::rename(&from, &to))?;
        sync(&self.root)
    }

    pub(super) fn publish(&self, journal: &Journal) -> Result<(), Error> {
        if self.phase()? != Phase::Staged {
            return Err(invalid(&self.root));
        }
        let staged = self.staged_path();
        identity::verify(&self.path, self.pos, &journal.old)?;
        identity::verify(&staged, self.pos, &journal.new)?;
        sync(&self.root.join(STAGED))?;
        journal.write(&self.root.join(DRAFT), self.pos)?;
        sync(&self.root)?;
        self.rename_marker(DRAFT, UNDO)?;
        // Register recovery before creating any backup. A workspace with
        // backups and no checksummed file list is never safe to discard.
        self.back_up(journal)?;
        sync(&self.root)?;

        // Add or replace payloads before switching the header. Obsolete
        // sidecars are removed only after their references are gone.
        for slot in journal.changed().filter(|id| journal.new.contains_key(id)) {
            let destination = self.live(slot);
            let source = Target::new(&staged, self.pos, slot);
            let old = journal.old.get(&slot).copied();
            destination.check(old)?;
            source.check(journal.new.get(&slot).copied())?;
            install(&source, &destination, old.is_some())?;
        }
        for slot in journal.changed().filter(|id| !journal.new.contains_key(id)) {
            let file = self.live(slot);
            file.check(journal.old.get(&slot).copied())?;
            remove(&file)?;
        }
        sync(&self.root.join(STAGED))?;
        sync(self.parent()?)?;
        identity::verify(&self.path, self.pos, &journal.new)?;
        self.rename_marker(UNDO, DONE)?;
        self.cleanup(Some(DONE)).map_err(|error| Error {
            path: error.path,
            pos: error.pos,
            kind: ErrorKind::Committed(Box::new(error.kind)),
        })
    }

    pub(super) fn recover(&self) -> Result<Recovery, Error> {
        match self.phase()? {
            Phase::Clean => Ok(Recovery::Clean),
            Phase::Staged => {
                self.discard()?;
                Ok(Recovery::Discarded)
            }
            Phase::Undo => {
                let journal = Journal::read(&self.root.join(UNDO), self.pos)?;
                self.restore(&journal)?;
                self.cleanup(Some(UNDO))?;
                Ok(Recovery::Restored)
            }
            Phase::Done => {
                let journal = Journal::read(&self.root.join(DONE), self.pos)?;
                identity::verify(&self.path, self.pos, &journal.new)?;
                self.cleanup(Some(DONE))?;
                Ok(Recovery::Committed)
            }
        }
    }

    fn restore(&self, journal: &Journal) -> Result<(), Error> {
        // Preflight every slot, even unchanged ones. A third state belongs
        // to another writer or damaged storage and must not be overwritten.
        let mut pending = Vec::new();
        for slot in 0..=MAIN {
            let file = self.live(slot);
            let old = journal.old.get(&slot).copied();
            let new = journal.new.get(&slot).copied();
            let bound = old
                .into_iter()
                .chain(new)
                .map(|stamp| stamp.len)
                .max()
                .unwrap_or(0);
            let current = file.read(bound)?;
            if current == old {
                continue;
            }
            if current != new {
                return Err(file.changed());
            }
            if old.is_some() {
                self.backup(slot).check(old)?;
            }
            pending.push(slot);
        }
        for slot in pending {
            let destination = self.live(slot);
            let new = journal.new.get(&slot).copied();
            destination.check(new)?;
            if let Some(&old) = journal.old.get(&slot) {
                let backup = self.backup(slot);
                backup.check(Some(old))?;
                install(&backup, &destination, new.is_some())?;
            } else {
                remove(&destination)?;
            }
        }
        sync(self.parent()?)?;
        identity::verify(&self.path, self.pos, &journal.old)
    }

    pub(super) fn discard(&self) -> Result<(), Error> {
        if self.phase()? != Phase::Staged {
            return Err(invalid(&self.root));
        }
        self.cleanup(None)
    }

    fn parent(&self) -> Result<&Path, Error> {
        self.path.parent().ok_or_else(|| invalid(&self.path))
    }
}

// A brand new path uses a link, which cannot overwrite an unexpected file.
// For a replacement, rename switches the entry without an absent-file gap.
fn install(source: &Target, destination: &Target, replace: bool) -> Result<(), Error> {
    mutate(&destination.path, destination.pos, || {
        if replace {
            fs::rename(&source.path, &destination.path)
        } else {
            fs::hard_link(&source.path, &destination.path)
        }
    })
}

fn remove(file: &Target) -> Result<(), Error> {
    mutate(&file.path, file.pos, || fs::remove_file(&file.path))
}
