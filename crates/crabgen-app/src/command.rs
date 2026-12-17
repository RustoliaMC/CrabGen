//! Render resolved requests as CLI arguments or shell commands without executing them.
//!
//! ```
//! use crabgen_app::{action::Request, command::{arguments, Shell}};
//!
//! let request = Request::Inspect("My world".into());
//! assert_eq!(arguments(&request)?, ["crabgen", "inspect", "--", "My world"]);
//! assert_eq!(Shell::Posix.render(&request)?, "crabgen inspect -- 'My world'");
//! # Ok::<(), &'static str>(())
//! ```

mod inspection;
mod maintenance;
mod planning;
mod settings;

use crate::action::{Request, Square};
use crate::selection::{Selection, Shape};
use std::path::Path;

/// Quoting rules for copyable commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    /// Windows `PowerShell` and `PowerShell` Core.
    PowerShell,
    /// A POSIX-compatible shell.
    Posix,
}

impl Shell {
    /// Use `PowerShell` on Windows and POSIX quoting on other platforms.
    #[must_use]
    pub const fn local() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Posix
        }
    }

    /// Human-readable name for the selected quoting convention.
    #[must_use]
    pub const fn name(self) -> &'static str {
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

    /// Quote each argument and join the result into a single command line.
    ///
    /// # Errors
    ///
    /// Returns an error if [`arguments`] fails, a value contains control characters
    /// or a `PowerShell` literal contains a typographic single quote.
    pub fn render(self, request: &Request) -> Result<String, &'static str> {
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

fn generator(args: &mut Vec<String>, seed: i64, preset: crate::profile::Preset, structures: bool) {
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

fn create_args(args: &mut Vec<String>, req: &crate::create::Request) -> Result<(), &'static str> {
    args.extend([
        "create".into(),
        format!("--data={}", path(&req.data)?),
        format!("--name={}", req.name),
        "--threads".into(),
        req.threads.to_string(),
    ]);
    generator(args, req.seed, req.preset, req.structures);
    settings::arguments(args, &req.options, req.spawn);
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
    batch: &crate::create::batch::Request,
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

/// Return the program name and unquoted argument tokens for a resolved request.
///
/// # Errors
///
/// Returns an error for non-Unicode paths or a batch argument that conflicts
/// with the reserved `--next` separator.
pub fn arguments(request: &Request) -> Result<Vec<String>, &'static str> {
    let mut args = vec!["crabgen".to_owned()];
    match request {
        Request::Selection(job) => planning::arguments(job, &mut args)?,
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
        Request::Maintenance(job) => maintenance::arguments(job, &mut args)?,
        Request::Inspection(job) => {
            inspection::arguments(job, &mut args);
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
    use super::{Request, Shell};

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
