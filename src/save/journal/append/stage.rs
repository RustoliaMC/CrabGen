//! Stage each present store with `RegionEdit`. New stores are separate,
//! private `RegionWriter` outputs, verified by reopening every stream.
use super::{
    Cancellation, Error, Files, Key, Plan, STORES, Scope, Session, Store, disk, files, payload,
    position,
};
use crate::save::journal::{DIRECTORY, transaction};
use crabgen_anvil::{Compression, Limits, PreparedEdit, Region, RegionEdit, RegionWriter};
use files::Stamp;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(in crate::save::journal) enum Staged {
    Existing(Box<PreparedEdit>),
    Fresh(PathBuf),
}

impl Staged {
    fn path(&self) -> &Path {
        match self {
            Self::Existing(edit) => edit.staged_path(),
            Self::Fresh(path) => path,
        }
    }

    pub(in crate::save::journal) fn publish(
        self,
        key: Key,
        root: &Path,
        scope: &Scope,
        after: &Files,
    ) -> Result<(), Error> {
        match self {
            Self::Existing(edit) => {
                disk::boundary(&key.path(root, scope))?;
                edit.commit()?;
            }
            Self::Fresh(path) => {
                let dir = path.parent().ok_or_else(|| Error::Invalid(path.clone()))?;
                let main = key.path(root, scope);
                let parent = main.parent().ok_or_else(|| Error::Invalid(main.clone()))?;
                for (&file, &expected) in
                    after.iter().filter(|(file, _)| file.store() == key.store())
                {
                    let destination = file.path(root, scope);
                    let source = file.local(dir, scope);
                    transaction::check(&source, expected)?;
                    // Numeric key order links every sidecar before the header.
                    disk::mutate(&destination, || fs::hard_link(&source, &destination))?;
                    transaction::check(&destination, expected)?;
                    disk::mutate(&source, || fs::remove_file(&source))?;
                }
                disk::sync(parent)?;
                disk::mutate(dir, || fs::remove_dir(dir))?;
                disk::sync(&root.join(DIRECTORY))?;
            }
        }
        Ok(())
    }
}

pub(in crate::save::journal) type Stores = Vec<(Key, Staged)>;

pub(in crate::save::journal) fn prepare(
    session: &Session,
    plan: &Plan<'_>,
    stop: &Cancellation,
) -> Result<(Stores, Files), Error> {
    let root = session.root();
    let mut after = plan.base.before.clone();
    let mut staged = Vec::new();
    for store in STORES {
        files::cancelled(Some(stop))?;
        if !plan.touches(store) {
            continue;
        }
        session.revalidate()?;
        let key = Key::primary(store);
        let result = if after.contains_key(&key) {
            existing(plan, store, &key.path(root, &plan.base.scope), stop)?
        } else {
            fresh(
                plan,
                store,
                &root.join(DIRECTORY).join(store.directory()),
                stop,
            )?
        };
        verify(plan, &mut after, store, result.path(), stop)?;
        staged.push((key, result));
    }
    Ok((staged, after))
}

fn existing(
    plan: &Plan<'_>,
    store: Store,
    path: &Path,
    stop: &Cancellation,
) -> Result<Staged, Error> {
    disk::boundary(path)?;
    let mut edit = RegionEdit::open(path, Limits::default())?;
    for record in plan.records.values() {
        files::cancelled(Some(stop))?;
        if let Some(bytes) = payload(record, store) {
            edit.write(position(record), plan.timestamp, Compression::Zlib, bytes)?;
        }
    }
    disk::boundary(path)?;
    Ok(Staged::Existing(Box::new(edit.prepare()?)))
}

fn fresh(plan: &Plan<'_>, store: Store, dir: &Path, stop: &Cancellation) -> Result<Staged, Error> {
    disk::mutate(dir, || fs::create_dir(dir))?;
    let path = dir.join(plan.base.scope.region.file_name());
    let mut writer = RegionWriter::create(&path)?;
    for record in plan.records.values() {
        files::cancelled(Some(stop))?;
        if let Some(bytes) = payload(record, store) {
            writer.write(position(record), plan.timestamp, Compression::Zlib, bytes)?;
        }
    }
    writer.finish()?;
    disk::sync(dir)?;
    Ok(Staged::Fresh(path))
}

fn verify(
    plan: &Plan<'_>,
    after: &mut Files,
    store: Store,
    path: &Path,
    stop: &Cancellation,
) -> Result<(), Error> {
    let dir = path
        .parent()
        .ok_or_else(|| Error::Invalid(path.to_owned()))?;
    let scope = &plan.base.scope;
    let mut region = Region::open(path)?;
    region.audit_sidecars()?;
    for record in plan.records.values() {
        files::cancelled(Some(stop))?;
        let Some(bytes) = payload(record, store) else {
            continue;
        };
        let pos = position(record);
        if region.read(pos, Limits::default())?.as_deref() != Some(bytes)
            || region.timestamp(pos)? != plan.timestamp
        {
            return Err(Error::Changed(path.to_owned()));
        }
    }
    for entry in region.entries() {
        let key = Key::external(store, entry.pos)?;
        if entry.external {
            update(after, key, &key.local(dir, scope))?;
        } else {
            after.remove(&key);
        }
    }
    update(after, Key::primary(store), path)
}

fn update(after: &mut Files, key: Key, path: &Path) -> Result<(), Error> {
    let stamp = Stamp::read(path, key.limit(), false)?;
    // Anvil leaves byte-identical data at its old filesystem identity.
    if !after.get(&key).is_some_and(|old| old.same_bytes(stamp)) {
        after.insert(key, stamp);
    }
    Ok(())
}
