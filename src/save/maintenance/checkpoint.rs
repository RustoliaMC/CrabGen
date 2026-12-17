//! Keep the approval and the next region token durable before publishing.
//! History is immutable and keyed by the region transaction's random ID.
//! An interrupted request is never automatically resumed.
mod disk;
mod record;

use super::{
    Cancellation, Dimension, Error, Operation, Plan, Progress, Session, io_error, journal, session,
};
use record::Checkpoint;
use std::path::Path;

pub(super) fn pending(root: &Path) -> Result<bool, Error> {
    disk::pending(root)
}

pub(super) fn apply(
    session: &mut Session,
    plan: &Plan,
    stop: &Cancellation,
    mut on_progress: impl FnMut(Progress),
) -> Result<Progress, Error> {
    let mut state = Checkpoint::new(plan);
    if plan.groups.is_empty() {
        return Ok(state.progress);
    }
    disk::create(session)?;
    for group in &plan.groups {
        if stop.cancelled() {
            break;
        }
        session.revalidate()?;
        let removed = if plan.operation == Operation::Compact {
            [0; 32]
        } else {
            group.rows
        };
        let previous = (state.progress.completed != 0).then_some(state);
        state.expected = group.token;
        disk::publish(session, previous.as_ref(), &state)?;
        let receipt = match journal::apply_mask(
            session,
            plan.dimension,
            group.region,
            removed,
            group.token,
            stop,
        ) {
            Ok(receipt) => receipt,
            Err(journal::Error::Cancelled) => return recover(session)?.ok_or(Error::Approval),
            Err(err) => return Err(err.into()),
        };
        state.record(session, &receipt)?;
        on_progress(state.progress);
    }
    if state.progress.completed != 0 {
        disk::retire(session, &state)?;
    }
    Ok(state.progress)
}

pub(super) fn recover(session: &mut Session) -> Result<Option<Progress>, Error> {
    session.revalidate()?;
    let Some(mut state) = disk::read(session.root())? else {
        if journal::pending(session.root())? {
            return Err(Error::Unowned(session.root().to_owned()));
        }
        disk::discard_draft(session.root())?;
        return Ok(None);
    };
    state.verify_world(session)?;
    disk::verify_history(session.root(), &state)?;
    if journal::pending_token(session.root())?.is_some_and(|token| token != state.expected) {
        return Err(Error::Unowned(session.root().to_owned()));
    }
    disk::discard_draft(session.root())?;
    match journal::recover(session)? {
        journal::Recovery::Committed(receipt) => state.record(session, &receipt)?,
        journal::Recovery::Clean | journal::Recovery::Discarded | journal::Recovery::Restored => {}
    }
    disk::retire(session, &state)?;
    Ok(Some(state.progress))
}
