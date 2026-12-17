//! Non-default creation options and spawn coordinates.
use crate::create::Spawn;
use crate::save::fresh::{Difficulty, GameMode, Options};

pub(super) fn arguments(args: &mut Vec<String>, options: &Options, spawn: Spawn) {
    match spawn {
        Spawn::Default => (),
        Spawn::Center => args.push("--spawn-at-center".into()),
        Spawn::Exact(position) => {
            args.push("--spawn".into());
            args.extend(position.map(|v| v.to_string()));
        }
    }
    if options.mode != GameMode::default() {
        args.extend(["--game-mode".into(), options.mode.to_string()]);
    }
    if options.difficulty != Difficulty::default() {
        args.extend(["--difficulty".into(), options.difficulty.to_string()]);
    }
    for (flag, enabled) in [
        ("--hardcore", options.hardcore),
        ("--cheats", options.cheats),
        ("--bonus-chest", options.bonus_chest),
    ] {
        if enabled {
            args.push(flag.into());
        }
    }
    for (name, value) in options.rules.overrides() {
        args.extend(["--rule".into(), format!("{name}={value}")]);
    }
    if let Some(border) = options.border {
        args.extend(["--border".into(), border.size().to_string()]);
        args.extend(border.center().map(|v| v.to_string()));
        args.extend([
            "--border-damage".into(),
            border.damage_per_block().to_string(),
            border.safe_zone().to_string(),
        ]);
        args.extend([
            "--border-warning".into(),
            border.warning_blocks().to_string(),
            border.warning_time().to_string(),
        ]);
    }
}
