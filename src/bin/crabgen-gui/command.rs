//! Canonical CLI replay of resolved desktop requests.

use crabgen::action::{Request, Square};
use crabgen::selection::{Selection, Shape};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shell {
    PowerShell,
    Posix,
}

impl Shell {
    pub(super) const fn local() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Posix
        }
    }

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::PowerShell => "PowerShell",
            Self::Posix => "POSIX shell",
        }
    }

    fn encode(self, token: &str) -> Result<String, &'static str> {
        if !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./=:".contains(&b))
        {
            return Ok(token.to_owned());
        }
        if token.chars().any(char::is_control) {
            return Err("Copy requires a path without control characters.");
        }
        let escaped = match self {
            Self::Posix => token.replace('\'', "'\\''"),
            // PowerShell also interprets typographic quotation marks as
            // delimiters. Never emit an ambiguous single-quoted literal.
            Self::PowerShell if token.contains(['‘', '’', '‚', '‛']) => {
                return Err("Copy requires a path without typographic single quotes.");
            }
            Self::PowerShell => token.replace('\'', "''"),
        };
        Ok(format!("'{escaped}'"))
    }

    pub(super) fn render(self, request: &Request) -> Result<String, &'static str> {
        arguments(request)?
            .iter()
            .map(|s| self.encode(s))
            .collect::<Result<Vec<_>, _>>()
            .map(|tokens| tokens.join(" "))
    }
}

fn path(path: &Path) -> Result<&str, &'static str> {
    path.to_str().ok_or("Copy requires a Unicode path.")
}

fn square(args: &mut Vec<String>, area: Square) {
    args.push(area.side.to_string());
    args.extend(area.center.map(|v| v.to_string()));
}

fn outline(args: &mut Vec<String>, prefix: &str, area: Selection) {
    if area.shape() != Shape::Square {
        args.extend([format!("--{prefix}shape"), area.shape().to_string()]);
    }
    let [width, depth] = area.dimensions();
    if width != depth {
        args.extend([format!("--{prefix}depth"), depth.to_string()]);
    }
}

fn coordinates(args: &mut Vec<String>, area: Selection) {
    square(
        args,
        Square {
            side: area.dimensions()[0],
            center: area.center(),
        },
    );
}

fn generator(
    args: &mut Vec<String>,
    seed: i64,
    preset: crabgen::profile::Preset,
    structures: bool,
) {
    args.extend([
        "--seed".into(),
        seed.to_string(),
        "--preset".into(),
        preset.to_string(),
    ]);
    if !structures {
        args.push("--no-structures".into());
    }
}

fn create_args(args: &mut Vec<String>, req: &crabgen::create::Request) -> Result<(), &'static str> {
    args.extend([
        "create".into(),
        format!("--data={}", path(&req.data)?),
        format!("--name={}", req.name),
        "--threads".into(),
        req.threads.to_string(),
    ]);
    generator(args, req.seed, req.preset, req.structures);
    crate::settings::arguments(args, &req.options, req.spawn);
    for (flag, area) in [("--nether", req.nether), ("--end", req.end)] {
        if let Some(area) = area {
            outline(
                args,
                if flag == "--nether" {
                    "nether-"
                } else {
                    "end-"
                },
                area,
            );
            args.push(flag.into());
            coordinates(args, area);
        }
    }
    outline(args, "", req.area);
    args.extend(["--".into(), path(&req.world)?.to_owned()]);
    coordinates(args, req.area);
    Ok(())
}
fn batch_args(
    args: &mut Vec<String>,
    batch: &crabgen::create::batch::Request,
) -> Result<(), &'static str> {
    let budget = batch.budget;
    args.extend([
        "batch".into(),
        "--threads".into(),
        budget.threads.to_string(),
        "--jobs".into(),
        budget.jobs.to_string(),
        "--memory-mib".into(),
        budget.memory_mib.to_string(),
        "--writers".into(),
        budget.writers.to_string(),
        "--".into(),
    ]);
    for (index, world) in batch.worlds.iter().enumerate() {
        if index != 0 {
            args.push("--next".into());
        }
        let mut tokens = Vec::new();
        create_args(&mut tokens, world)?;
        if tokens.iter().any(|token| token == "--next") {
            return Err("The value --next is reserved for separating worlds.");
        }
        args.extend(tokens);
    }
    Ok(())
}
pub(super) fn arguments(request: &Request) -> Result<Vec<String>, &'static str> {
    let mut args = vec!["crabgen".to_owned()];
    match request {
        Request::Selection(job) => crate::planning::arguments(job, &mut args)?,
        Request::Plan { area, world } => {
            args.push("plan".into());
            square(&mut args, *area);
            if let Some((settings, dimension)) = world {
                args.extend([
                    "--game-version".into(),
                    settings.version.to_string(),
                    "--dimension".into(),
                    dimension.to_string(),
                ]);
                generator(
                    &mut args,
                    settings.seed,
                    settings.preset,
                    settings.structures,
                );
            }
        }
        Request::Benchmark {
            area,
            data,
            seeds,
            threads,
        } => {
            args.push("benchmark".into());
            square(&mut args, *area);
            args.push(format!("--data={}", path(data)?));
            args.extend(["--threads".into(), threads.to_string()]);
            for seed in seeds {
                args.extend(["--seed".into(), seed.to_string()]);
            }
        }
        Request::Batch(batch) => batch_args(&mut args, batch)?,
        Request::Create(req) => create_args(&mut args, req)?,
        Request::Maintenance(job) => crate::maintenance::arguments(job, &mut args)?,
        Request::Inspection(job) => {
            crate::inspection::arguments(job, &mut args);
            args.extend(["--".into(), path(&job.world)?.to_owned()]);
        }
        Request::Inspect(world) => {
            args.extend(["inspect".into(), "--".into(), path(world)?.to_owned()]);
        }
        Request::Verify {
            area,
            world,
            seed,
            dimension,
            preset,
            structures,
        } => {
            args.extend(["verify".into(), "--dimension".into(), dimension.to_string()]);
            generator(&mut args, *seed, *preset, *structures);
            outline(&mut args, "", *area);
            args.extend(["--".into(), path(world)?.to_owned()]);
            coordinates(&mut args, *area);
        }
        Request::Versions => args.push("versions".into()),
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;
    use crabgen::profile::{Dimension, Preset, WorldSettings};

    fn custom() -> crabgen::save::fresh::Options {
        use crabgen::save::fresh::{Difficulty, GameMode, Options, WorldBorder};
        let mut opts = Options {
            mode: GameMode::Creative,
            cheats: true,
            bonus_chest: true,
            difficulty: Difficulty::Normal,
            border: Some(
                WorldBorder::new([-16.25, 511.5], 1600.0)
                    .unwrap()
                    .with_damage(0.3, 9.5)
                    .unwrap()
                    .with_warning(8, 500)
                    .unwrap(),
            ),
            ..Options::default()
        };
        opts.rules.set("spawn_mobs", "false").unwrap();
        opts
    }

    fn shaped_request(area: Square, world: &Path) -> Request {
        Request::Create(crabgen::create::Request {
            area: Selection::centered(
                Shape::Ellipse,
                area.center,
                crabgen::selection::Size::Dimensions([448, 256]),
            )
            .unwrap(),
            world: world.to_owned(),
            name: "L'été 🦀".into(),
            threads: 3.try_into().unwrap(),
            data: "../A cache".into(),
            seed: i64::MIN,
            preset: Preset::Superflat,
            nether: Some(
                Selection::centered(
                    Shape::Rectangle,
                    [-32, 48],
                    crabgen::selection::Size::Dimensions([64, 128]),
                )
                .unwrap(),
            ),
            end: Some(
                Selection::centered(
                    Shape::Star,
                    [1280, -64],
                    crabgen::selection::Size::Side(128),
                )
                .unwrap(),
            ),
            structures: false,
            spawn: crabgen::create::Spawn::Exact([-11, -60, 512]),
            options: Box::new(custom()),
        })
    }

    #[test]
    fn replay_through_the_cli_parser() {
        let area = Square {
            side: 512,
            center: [-16, 512],
        };
        let world = std::path::PathBuf::from("-L'été 🦀 $HOME");
        for request in [
            Request::Plan { area, world: None },
            Request::Plan {
                area,
                world: Some((
                    WorldSettings {
                        preset: Preset::LargeBiomes,
                        structures: false,
                        ..WorldSettings::normal(i64::MIN)
                    },
                    Dimension::End,
                )),
            },
            Request::Benchmark {
                area,
                data: world.clone(),
                seeds: vec![i64::MIN, i64::MAX, 0],
                threads: 3.try_into().unwrap(),
            },
            shaped_request(area, &world),
            Request::Inspect(world.clone()),
            Request::Verify {
                area: Selection::centered(
                    Shape::Circle,
                    area.center,
                    crabgen::selection::Size::Side(area.side),
                )
                .unwrap(),
                world,
                seed: i64::MIN,
                dimension: Dimension::End,
                preset: Preset::Amplified,
                structures: false,
            },
            Request::Versions,
        ] {
            let parsed = Cli::try_parse_from(arguments(&request).unwrap())
                .unwrap()
                .request()
                .unwrap();
            if let Request::Create(world) = &request {
                let mut other = world.clone();
                other.world = "second world".into();
                other.seed = i64::MAX;
                let batch = Request::Batch(crabgen::create::batch::Request {
                    worlds: vec![world.clone(), other],
                    budget: crabgen::create::batch::Budget::default(),
                });
                let result = Cli::try_parse_from(arguments(&batch).unwrap())
                    .unwrap()
                    .request()
                    .unwrap();
                assert_eq!(result, Some(batch));
            }
            assert_eq!(parsed, Some(request));
        }
    }

    #[test]
    fn quote_paths_and_reject_multiline_commands() {
        let req = Request::Inspect("C:/a b/x's $HOME;echo".into());
        assert_eq!(
            Shell::PowerShell.render(&req).unwrap(),
            "crabgen inspect -- 'C:/a b/x''s $HOME;echo'"
        );
        assert_eq!(
            Shell::Posix.render(&req).unwrap(),
            "crabgen inspect -- 'C:/a b/x'\\''s $HOME;echo'"
        );
        assert!(
            Shell::PowerShell
                .render(&Request::Inspect("a’;echo".into()))
                .is_err()
        );
        assert!(
            Shell::Posix
                .render(&Request::Inspect("a\nb".into()))
                .is_err()
        );
    }
}
