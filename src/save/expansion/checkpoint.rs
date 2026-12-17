//! Admission tickets bind even a byte-identical proposed region to this
//! specific expansion. Replay verifies identity before consuming a receipt.
use super::{
    Cancellation, Error, Plan, Progress, Session, disk, journal, maintenance,
    record::{State, Ticket},
};

pub(super) fn apply(
    session: &mut Session,
    plan: &Plan<'_>,
    stop: &Cancellation,
    mut report: impl FnMut(&Progress),
) -> Result<Progress, Error> {
    let mut progress = Progress::new(plan);
    let mut previous: Option<State> = None;
    if plan.summary.inserted + plan.summary.promoted != 0 {
        for group in &plan.groups {
            if stop.cancelled() {
                return Ok(progress);
            }
            group.initialize(session)?;
        }
        disk::initialize(session)?;
    }
    // New native store directories can change the world profile exactly
    // once during setup. Every original file remains pinned independently.
    let world = journal::world_id(session.root(), plan.dimension)?;
    for group in &plan.groups {
        if stop.cancelled() {
            break;
        }
        let counts = group.summary();
        if counts.inserted + counts.promoted == 0 {
            group.revalidate(session, world)?;
            progress.advance(counts)?;
            if let Some(prior) = &previous {
                let next = State {
                    world,
                    ticket: prior.ticket,
                    progress: progress.clone(),
                };
                disk::publish(session, Some(prior), &next)?;
                previous = Some(next);
            }
        } else {
            let ticket = Ticket::new(group)?;
            let mut state = State {
                world,
                ticket,
                progress,
            };
            disk::publish(session, previous.as_ref(), &state)?;
            let receipt = match group.publish_bound(session, world, ticket.id, stop) {
                Ok(receipt) => receipt,
                Err(journal::Error::Cancelled) => return recover(session)?.ok_or(Error::Approval),
                Err(err) => return Err(err.into()),
            };
            record(session, &mut state, &receipt)?;
            progress = state.progress.clone();
            previous = Some(state);
        }
        report(&progress);
    }
    if let Some(state) = previous {
        disk::retire(session, &state)?;
    }
    Ok(progress)
}

fn record(
    session: &mut Session,
    state: &mut State,
    receipt: &journal::Receipt,
) -> Result<(), Error> {
    state.verify(session)?;
    let root = session.root();
    if !state.ticket.matches(receipt) || receipt.dimension != state.progress.dimension {
        return Err(Error::Conflict(root.to_owned()));
    }
    let masks = receipt.appended.as_deref().ok_or(Error::Approval)?;
    if state.progress.last.as_ref() != Some(receipt) {
        if state
            .progress
            .last
            .as_ref()
            .is_some_and(|r| r.id == receipt.id)
        {
            return Err(Error::Conflict(root.to_owned()));
        }
        let previous = state.clone();
        state.progress.advance(masks.within(&[u32::MAX; 32]))?;
        state.progress.last = Some(receipt.clone());
        disk::history(session, state)?;
        disk::publish(session, Some(&previous), state)?;
    }
    disk::verify_history(root, state)?;
    #[cfg(test)]
    super::tests::boundary(root)?;
    journal::acknowledge_expansion(session, receipt)?;
    Ok(())
}

pub(super) fn recover(session: &mut Session) -> Result<Option<Progress>, Error> {
    session.revalidate()?;
    let root = session.root();
    if maintenance::checkpoint_pending(root).map_err(|_| Error::Invalid(root.to_owned()))? {
        return Err(Error::Conflict(root.to_owned()));
    }
    let Some(mut state) = disk::active(root)? else {
        if journal::pending(root)? {
            return Err(Error::Conflict(root.to_owned()));
        }
        disk::discard(root)?;
        return Ok(None);
    };
    state.verify(session)?;
    disk::verify_history(root, &state)?;
    disk::discard(root)?;
    let ticket = state.ticket;
    match journal::recover_expansion(session, ticket.id, ticket.token, ticket.region)? {
        journal::Recovery::Committed(receipt) => record(session, &mut state, &receipt)?,
        journal::Recovery::Clean | journal::Recovery::Discarded | journal::Recovery::Restored => {}
    }
    disk::retire(session, &state)?;
    Ok(Some(state.progress))
}
