//! Inspection targets, dimensions and record limits.
use super::planning;
use crate::action::inspection::{self, Scope};

pub(super) fn arguments(job: &inspection::Request, args: &mut Vec<String>) {
    args.push("inspect".into());
    match &job.scope {
        Scope::Inventory(_) => args.push("--inventory".into()),
        Scope::Region { position, .. } => {
            args.extend(["--scan".into(), "--region".into()]);
            args.extend(position.map(|n| n.to_string()));
        }
        Scope::Scan {
            anchor, adjustment, ..
        } => {
            args.push("--scan".into());
            planning::anchor_args(args, anchor, *adjustment);
        }
    }
    if let Some(dimension) = job.scope.dimension() {
        args.extend(["--dimension".into(), dimension.to_string()]);
    }
    args.extend(["--limit".into(), job.limit.to_string()]);
}
