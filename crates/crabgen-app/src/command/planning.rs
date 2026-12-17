//! Selection dimensions, anchors and plan options.
use crate::action::selection::{Adjustment, Anchor, Request as Job};
use crate::selection::{Selection, Size};

fn extent(args: &mut Vec<String>, size: Size) {
    match size {
        Size::Side(n) => args.extend(["--side".into(), n.to_string()]),
        Size::Radius(n) => args.extend(["--radius".into(), n.to_string()]),
        Size::Radii([x, z]) => args.extend(["--radii".into(), x.to_string(), z.to_string()]),
        Size::Dimensions([x, z]) => args.extend([
            "--width".into(),
            x.to_string(),
            "--depth".into(),
            z.to_string(),
        ]),
    }
}

fn area_args(args: &mut Vec<String>, area: Selection) {
    args.extend([
        "--shape".into(),
        area.shape().to_string(),
        "--center".into(),
    ]);
    args.extend(area.center().map(|x| x.to_string()));
    let size = area.dimensions();
    if size[0] == size[1] {
        extent(args, Size::Side(size[0]));
    } else {
        extent(args, Size::Dimensions(size));
    }
}

pub(super) fn arguments(job: &Job, args: &mut Vec<String>) -> Result<(), &'static str> {
    args.push("plan".into());
    match job {
        Job::Area { area, world } => {
            area_args(args, *area);
            if let Some((settings, dimension)) = world {
                args.extend([
                    "--seed".into(),
                    settings.seed.to_string(),
                    "--game-version".into(),
                    settings.version.to_string(),
                    "--dimension".into(),
                    dimension.to_string(),
                    "--preset".into(),
                    settings.preset.to_string(),
                ]);
                if !settings.structures {
                    args.push("--no-structures".into());
                }
            }
        }
        Job::Existing {
            path,
            dimension,
            anchor,
            adjustment,
        } => {
            let name = super::path(path)?;
            args.extend([
                format!("--world={name}"),
                "--dimension".into(),
                dimension.to_string(),
            ]);
            anchor_args(args, anchor, *adjustment);
        }
    }
    Ok(())
}

pub(super) fn anchor_args(args: &mut Vec<String>, anchor: &Anchor, adjustment: Adjustment) {
    match anchor {
        Anchor::Area(area) => area_args(args, *area),
        Anchor::Spawn { shape, size } => {
            args.extend(["--shape".into(), shape.to_string(), "--spawn".into()]);
            extent(args, *size);
        }
        Anchor::Border(shape) => {
            args.extend(["--shape".into(), shape.to_string(), "--border".into()]);
        }
    }
    match adjustment {
        Adjustment::Expand(n) => args.extend(["--expand".into(), n.to_string()]),
        Adjustment::Contract(n) => args.extend(["--contract".into(), n.to_string()]),
        Adjustment::None => (),
    }
}
