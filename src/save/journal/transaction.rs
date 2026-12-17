//! One world decision spans three independent Anvil transactions.
//! All changed originals remain reachable until the caller checkpoints.
use super::append::{
    Addition,
    stage::{Staged, Stores},
};
use super::{
    Cancellation, DIRECTORY, Error, Files, Key, Ledger, Plan, Receipt, Recovery, Session,
    disk::{self, COMMITTED, Workspace},
    files::{self, Stamp, View},
};
use crabgen_anvil::{Limits, RegionEdit};
use std::{fs, path::Path};

pub(super) fn apply(session: &Session, plan: &Plan, stop: &Cancellation) -> Result<Receipt, Error> {
    execute(session, plan, None, None, stop, || {
        prepare(session, plan, stop)
    })
}

pub(super) fn execute(
    session: &Session,
    plan: &Plan,
    addition: Option<Addition>,
    ticket: Option<[u8; 16]>,
    stop: &Cancellation,
    prepare: impl FnOnce() -> Result<(Stores, Files), Error>,
) -> Result<Receipt, Error> {
    files::cancelled(Some(stop))?;
    verify_world(session, plan)?;
    let root = session.root();
    let dir = root.join(DIRECTORY);
    let id = if let Some(id) = ticket {
        id
    } else {
        let mut id = [0; 16];
        getrandom::fill(&mut id)?;
        id
    };
    let mut ledger = Ledger {
        id,
        plan: plan.clone(),
        addition,
        after: None,
    };
    disk::create(session)?;
    disk::activate(&dir, &ledger)?;
    let (staged, after) = prepare()?;
    verify_set(session, plan, &plan.before, View::Staged)?;
    ledger.after = Some(after);
    disk::activate(&dir, &ledger)?;
    let after = ledger
        .after
        .as_ref()
        .ok_or_else(|| Error::Invalid(dir.clone()))?;
    backup(root, &dir, plan, after, stop)?;
    files::cancelled(Some(stop))?;
    // Cancellation is deferred from this point through the commit decision.
    for (key, edit) in staged {
        verify_world(session, plan)?;
        edit.publish(key, root, &plan.scope, after)?;
    }
    verify_set(session, plan, after, View::Published)?;
    disk::commit(&dir, &ledger)?;
    Ok(ledger.receipt())
}

fn prepare(session: &Session, plan: &Plan, stop: &Cancellation) -> Result<(Stores, Files), Error> {
    let mut staged = Vec::new();
    let mut after = plan.before.clone();
    after.retain(|key, _| !key.deleted(&plan.scope));
    let mut total = 0;
    let mut deleted = 0;
    for (&key, &original) in plan.before.iter().filter(|(key, _)| key.main()) {
        files::cancelled(Some(stop))?;
        verify_world(session, plan)?;
        let path = key.path(session.root(), &plan.scope);
        disk::boundary(&path)?;
        let mut edit = RegionEdit::open(&path, Limits::default())?;
        let victims: Vec<_> = edit
            .source()
            .entries()
            .filter(|e| plan.scope.removes(e.pos.slot()))
            .map(|e| e.pos)
            .collect();
        for pos in victims {
            if !edit.delete(pos)? {
                return Err(Error::Target(pos));
            }
        }
        disk::boundary(&path)?;
        let verified = edit.prepare()?;
        let stamp = Stamp::read(verified.staged_path(), key.limit(), false)?;
        // Anvil leaves byte-identical files at their existing identity.
        if !stamp.same_bytes(original) {
            after.insert(key, stamp);
        }
        total += verified.report().after_bytes;
        deleted += verified.report().deletions as u64;
        staged.push((key, Staged::Existing(Box::new(verified))));
    }
    if total != plan.summary.after_bytes || deleted != u64::from(plan.summary.deletions) {
        return Err(Error::Changed(session.root().to_owned()));
    }
    Ok((staged, after))
}

fn backup(
    root: &Path,
    dir: &Path,
    plan: &Plan,
    after: &Files,
    stop: &Cancellation,
) -> Result<(), Error> {
    for (&key, &stamp) in &plan.before {
        files::cancelled(Some(stop))?;
        if after.get(&key) == Some(&stamp) {
            continue;
        }
        let path = key.path(root, &plan.scope);
        let backup = key.backup(dir);
        disk::mutate(&backup, || fs::hard_link(&path, &backup))?;
        check(&backup, stamp)?;
    }
    disk::sync(dir)
}

pub(super) fn check(path: &Path, expected: Stamp) -> Result<(), Error> {
    if Stamp::read(path, expected.len, true)? != expected {
        return Err(Error::Changed(path.to_owned()));
    }
    Ok(())
}

fn verify_world(session: &Session, plan: &Plan) -> Result<(), Error> {
    session.revalidate()?;
    if files::world(session.root(), plan.scope.dimension)? != plan.world {
        return Err(Error::Changed(session.root().to_owned()));
    }
    Ok(())
}

fn current(session: &Session, plan: &Plan, view: View) -> Result<Files, Error> {
    verify_world(session, plan)?;
    files::inventory(session.root(), &plan.scope, None, view)
}

pub(super) fn verify_set(
    session: &Session,
    plan: &Plan,
    expected: &Files,
    view: View,
) -> Result<(), Error> {
    let actual = current(session, plan, view)?;
    if let Some(&key) = actual
        .keys()
        .chain(expected.keys())
        .find(|key| actual.get(key) != expected.get(key))
    {
        return Err(Error::Changed(key.path(session.root(), &plan.scope)));
    }
    Ok(())
}

fn verify_backups(dir: &Path, workspace: &Workspace, ledger: &Ledger) -> Result<(), Error> {
    for &key in &workspace.backups {
        let path = key.backup(dir);
        let old = ledger
            .plan
            .before
            .get(&key)
            .ok_or_else(|| Error::Invalid(path.clone()))?;
        if ledger.after.as_ref().and_then(|files| files.get(&key)) == Some(old) {
            return Err(Error::Invalid(path));
        }
        check(&path, *old)?;
    }
    Ok(())
}

pub(super) fn acknowledge(session: &Session, receipt: &Receipt) -> Result<(), Error> {
    session.revalidate()?;
    let dir = session.root().join(DIRECTORY);
    let workspace = Workspace::read(&dir)?;
    let Some((COMMITTED, ledger)) = &workspace.marker else {
        return Err(Error::Changed(dir));
    };
    if ledger.receipt() != *receipt {
        return Err(Error::Approval);
    }
    let after = ledger
        .after
        .as_ref()
        .ok_or_else(|| Error::Invalid(dir.clone()))?;
    verify_set(session, &ledger.plan, after, View::Published)?;
    verify_backups(&dir, &workspace, ledger)?;
    workspace.cleanup(&dir)
}

pub(super) fn recover(session: &Session) -> Result<Recovery, Error> {
    session.revalidate()?;
    let root = session.root();
    let dir = root.join(DIRECTORY);
    let workspace = Workspace::read(&dir)?;
    let Some((marker, ledger)) = &workspace.marker else {
        if workspace.draft {
            workspace.cleanup(&dir)?;
            return Ok(Recovery::Discarded);
        }
        return Ok(Recovery::Clean);
    };
    let plan = &ledger.plan;
    verify_world(session, plan)?;
    verify_backups(&dir, &workspace, ledger)?;
    if *marker == COMMITTED {
        let after = ledger
            .after
            .as_ref()
            .ok_or_else(|| Error::Invalid(dir.clone()))?;
        verify_set(session, plan, after, View::Published)?;
        return Ok(Recovery::Committed(ledger.receipt()));
    }
    // Validate the complete set before allowing even inner rollback.
    rollback_keys(session, &dir, ledger)?;
    for &key in plan.before.keys().filter(|key| key.main()) {
        let path = key.path(root, &plan.scope);
        disk::boundary(&path)?;
        RegionEdit::recover(path)?;
    }
    // Inner rollback may have restored one store. Recompute remaining work.
    for key in rollback_keys(session, &dir, ledger)? {
        restore(session, &dir, ledger, key)?;
    }
    verify_set(session, plan, &plan.before, View::Rollback)?;
    workspace.cleanup(&dir)?;
    Ok(if ledger.after.is_some() {
        Recovery::Restored
    } else {
        Recovery::Discarded
    })
}

fn rollback_keys(session: &Session, dir: &Path, ledger: &Ledger) -> Result<Vec<Key>, Error> {
    let plan = &ledger.plan;
    let actual = current(session, plan, View::Rollback)?;
    let mut rollback = Vec::new();
    for (&key, &old) in &plan.before {
        if actual.get(&key) == Some(&old) {
            continue;
        }
        let Some(after) = &ledger.after else {
            return Err(Error::Changed(key.path(session.root(), &plan.scope)));
        };
        if actual.get(&key) != after.get(&key) {
            return Err(Error::Changed(key.path(session.root(), &plan.scope)));
        }
        check(&key.backup(dir), old)?;
        rollback.push(key);
    }
    // Restore references to old files first. Then remove new headers
    // before removing their newly introduced sidecars.
    for (&key, stamp) in actual
        .iter()
        .rev()
        .filter(|(key, _)| !plan.before.contains_key(key))
    {
        if ledger.after.as_ref().and_then(|after| after.get(&key)) != Some(stamp) {
            return Err(Error::Changed(key.path(session.root(), &plan.scope)));
        }
        rollback.push(key);
    }
    Ok(rollback)
}

fn restore(session: &Session, dir: &Path, ledger: &Ledger, key: Key) -> Result<(), Error> {
    let plan = &ledger.plan;
    verify_world(session, plan)?;
    let path = key.path(session.root(), &plan.scope);
    if !plan.before.contains_key(&key) {
        let expected = ledger
            .after
            .as_ref()
            .and_then(|after| after.get(&key))
            .ok_or_else(|| Error::Changed(path.clone()))?;
        check(&path, *expected)?;
        disk::mutate(&path, || fs::remove_file(&path))?;
        return disk::sync(path.parent().ok_or_else(|| Error::Invalid(path.clone()))?);
    }
    let backup = key.backup(dir);
    let old = plan
        .before
        .get(&key)
        .ok_or_else(|| Error::Invalid(backup.clone()))?;
    check(&backup, *old)?;
    if let Some(&new) = ledger.after.as_ref().and_then(|after| after.get(&key)) {
        check(&path, new)?;
        disk::mutate(&path, || fs::rename(&backup, &path))?;
    } else {
        // Sidecars precede their primary file in numeric key order.
        disk::mutate(&path, || fs::hard_link(&backup, &path))?;
    }
    disk::sync(path.parent().ok_or_else(|| Error::Invalid(path.clone()))?)
}
