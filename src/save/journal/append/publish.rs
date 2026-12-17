//! Absent directories become persistent store infrastructure. The world
//! marker covers creation of every MCA and MCC, including a completely
//! uninitialized dimension. Cleanup recognizes only exact, planned paths.
use super::{
    Cancellation, Error, Key, Ledger, Plan, Receipt, STORES, Session, Store, disk, files, payload,
    session, stage,
};
use crate::save::{
    journal::{io_error, transaction},
    maintenance,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

impl Plan<'_> {
    pub(super) fn touches(&self, store: Store) -> bool {
        self.records.values().any(|r| payload(r, store).is_some())
    }
}

pub(super) fn apply(
    plan: &Plan<'_>,
    session: &Session,
    stop: &Cancellation,
) -> Result<Option<Receipt>, Error> {
    let root = session.root();
    let mut base = plan.base.clone();
    files::cancelled(Some(stop))?;
    transaction::verify_set(session, &base, &base.before, files::View::Preview)?;
    if maintenance::pending(root).map_err(|_| Error::Invalid(root.to_owned()))? {
        return Err(Error::Pending(root.to_owned()));
    }
    if plan.records.is_empty() {
        return Ok(None);
    }
    let mut dim = root.to_owned();
    for component in base.scope.dimension.directory().split('/') {
        dim.push(component);
        ensure_dir(&dim)?;
    }
    for store in STORES {
        if plan.touches(store) {
            ensure_dir(&dim.join(store.directory()))?;
        }
    }
    // Re-pin newly initialized store directories. The approval token still
    // identifies the original input, including previously absent stores.
    session.revalidate()?;
    base.world = files::world(root, base.scope.dimension)?;
    transaction::verify_set(session, &base, &base.before, files::View::Preview)?;
    transaction::execute(session, &base, Some(plan.addition.clone()), stop, || {
        stage::prepare(session, plan, stop)
    })
    .map(Some)
}

fn ensure_dir(dir: &Path) -> Result<(), Error> {
    if !session::present(dir, true)? {
        disk::mutate(dir, || fs::create_dir(dir))?;
        disk::sync(dir.parent().ok_or_else(|| Error::Invalid(dir.to_owned()))?)?;
    }
    Ok(())
}

pub(in crate::save::journal) fn scratch(
    dir: &Path,
    store: Store,
    ledger: &Ledger,
) -> Result<Vec<PathBuf>, Error> {
    let scope = &ledger.plan.scope;
    let main = Key::primary(store);
    let invalid = || Error::Invalid(dir.to_owned());
    let change = ledger.addition.as_ref().ok_or_else(invalid)?;
    if ledger.plan.before.contains_key(&main) || !session::present(dir, true)? {
        return Err(invalid());
    }
    let mut files = Vec::new();
    for item in fs::read_dir(dir).map_err(io_error(dir))? {
        let path = item.map_err(io_error(dir))?.path();
        let key = if path == main.local(dir, scope) {
            main
        } else {
            let pos = session::parse_sidecar(&path)?;
            if pos.region() != scope.region || !change.masks.changed(pos.slot()) {
                return Err(Error::Invalid(path));
            }
            Key::external(store, pos)?
        };
        if let Some(after) = &ledger.after {
            transaction::check(&path, *after.get(&key).ok_or_else(invalid)?)?;
        } else {
            session::check_file(&path, false)?;
        }
        files.push(path);
    }
    Ok(files)
}
