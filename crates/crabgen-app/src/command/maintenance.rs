//! Expansion, editing and recovery commands, including explicit approvals.
use super::{path, planning};
use crate::action::maintenance::{self, Change, Mode};
use crate::save::maintenance::Side;

pub(super) fn arguments(
    job: &maintenance::Request,
    args: &mut Vec<String>,
) -> Result<(), &'static str> {
    let world = match job {
        maintenance::Request::Pending(world) => {
            args.extend(["recover".into(), "--dry-run".into()]);
            world
        }
        maintenance::Request::Recover(world) => {
            args.extend(["recover".into(), "--confirm-recovery".into()]);
            world
        }
        maintenance::Request::Expand { request, confirm } => {
            let data = path(&request.data)?;
            args.extend([
                "expand".into(),
                format!("--data={data}"),
                "--dimension".into(),
                request.dimension.to_string(),
                "--threads".into(),
                request.threads.to_string(),
            ]);
            planning::anchor_args(args, &request.anchor, request.adjustment);
            if let Some(token) = confirm {
                args.extend(["--confirm".into(), token.to_string()]);
            } else {
                args.push("--dry-run".into());
            }
            &request.world
        }
        maintenance::Request::Edit {
            world,
            dimension,
            change,
            mode,
        } => {
            match change {
                Change::Compact => args.push("compact".into()),
                Change::Trim {
                    anchor,
                    adjustment,
                    side,
                    max_inhabited_time,
                } => {
                    args.push("trim".into());
                    planning::anchor_args(args, anchor, *adjustment);
                    args.push(
                        match side {
                            Side::Inside => "--inside",
                            Side::Outside => "--outside",
                        }
                        .into(),
                    );
                    if let Some(limit) = max_inhabited_time {
                        args.extend(["--max-inhabited-time".into(), limit.to_string()]);
                    } else {
                        args.push("--all-inhabited".into());
                    }
                }
            }
            args.extend(["--dimension".into(), dimension.to_string()]);
            match mode {
                Mode::Preview(page) => {
                    args.extend(["--dry-run".into(), "--page".into(), page.to_string()]);
                }
                Mode::Apply(token) => args.extend(["--confirm".into(), token.to_string()]),
            }
            world
        }
    };
    args.extend(["--".into(), path(world)?.to_owned()]);
    Ok(())
}
