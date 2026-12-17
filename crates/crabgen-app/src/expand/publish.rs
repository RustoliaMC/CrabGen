//! Preflight all regions before admitting any write. The original
//! files remain pinned through the journal's publication checks.

use super::{
    Error, Inputs, Progress, Report, Request, Session, check, expansion,
    generate::{Output, position},
};
use crate::{decorated::Record, save::append};
use crabgen_scheduler::Cancellation;
use std::collections::BTreeMap;

#[derive(Default)]
struct Group<'a> {
    records: Vec<&'a Record>,
    baselines: Vec<&'a Record>,
}

fn groups(output: &Output) -> BTreeMap<(i32, i32), Group<'_>> {
    let key = |r: &Record| {
        let region = position(r).region();
        (region.z(), region.x())
    };
    let mut groups = BTreeMap::<_, Group>::new();
    let proposal = &output.proposed;
    for r in proposal.records.iter().chain(&proposal.support) {
        groups.entry(key(r)).or_default().records.push(r);
    }
    for r in &output.previous {
        if let Some(group) = groups.get_mut(&key(r)) {
            group.baselines.push(r);
        }
    }
    groups
}

impl Request {
    pub(super) fn publish(
        &self,
        owner: &mut Session,
        inputs: &Inputs,
        output: &Output,
        stop: &Cancellation,
        mut notify: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let mut plans = Vec::new();
        for group in groups(output).into_values() {
            check(stop)?;
            if group
                .records
                .iter()
                .any(|r| inputs.slots.status(position(r)).is_none())
            {
                return Err(Error::Footprint);
            }
            // Fresh Anvil writes use the deterministic zero timestamp.
            plans.push(append::Plan::with_baselines(
                owner,
                self.dimension,
                group.records,
                group.baselines,
                0,
                stop,
            )?);
        }
        let plan = expansion::Plan::new(owner, self.dimension, inputs.preview.token, plans, stop)?;
        inputs.settings.revalidate(owner)?;
        inputs.slots.revalidate(owner, stop)?;
        let progress = plan.apply(owner, plan.token(), stop, |p| {
            notify(Progress::Committed(p.completed, p.total));
        })?;
        let mut report = Report {
            groups: progress.completed,
            total: progress.total,
            ..Report::default()
        };
        let committed = usize::try_from(progress.completed).map_err(|_| Error::Footprint)?;
        for group in plan.groups().iter().take(committed) {
            let n = group.masks().within(&self.area.rows(group.region()));
            report.saved += u64::from(n.inserted + n.promoted);
            report.skipped += u64::from(n.skipped_full);
        }
        report.support = (progress.inserted + progress.promoted)
            .checked_sub(report.saved)
            .ok_or(Error::Footprint)?;
        if report.completed() && report.saved + report.skipped != self.area.chunk_count() {
            return Err(Error::Footprint);
        }
        Ok(report)
    }
}
