//! Headless entry point for the `CrabGen` application.

mod cli;

use clap::{CommandFactory, Parser};
pub use cli::Cli;
use crabgen_app::action::{self, Cancellation, Progress, Request};
use std::{error::Error, process::ExitCode, time::Duration};

fn execute(cli: Cli) -> Result<ExitCode, Box<dyn Error>> {
    let Some(request) = cli.request()? else {
        Cli::command().print_help()?;
        return Ok(ExitCode::SUCCESS);
    };
    announce(&request)?;
    let start = std::time::Instant::now();
    let mut next = Duration::from_secs(1);
    let report = request.run(&Cancellation::default(), |event| {
        if let Progress::Create(stage) = event {
            eprintln!("{stage}");
        }
        if let Progress::Batch(index, state) = event {
            eprintln!("[{}] {state}", index + 1);
        }
        if let Progress::Maintenance(stage) = event
            && (stage.counts().is_none_or(|(done, total)| done == total) || start.elapsed() >= next)
        {
            eprintln!("{stage}");
            next = start.elapsed() + Duration::from_secs(1);
        }
        if let Progress::Inspection {
            dimension,
            regions,
            full,
            partial,
        } = event
            && start.elapsed() >= next
        {
            eprintln!(
                "Inspecting {dimension}    {regions} files    {full} full    {partial} partial"
            );
            next = start.elapsed() + Duration::from_secs(1);
        }
        if let Progress::Benchmark(p) = event
            && p.elapsed >= next
        {
            eprintln!(
                "{}/{} chunks    {:.2} chunks/s",
                p.completed,
                p.total,
                p.rate()
            );
            next = p.elapsed + Duration::from_secs(1);
        }
    })?;
    println!("{report}");
    Ok(match report {
        action::Report::Maintenance(report) if report.interrupted() => ExitCode::FAILURE,
        action::Report::Inspection(report) if report.has_errors() => ExitCode::FAILURE,
        action::Report::Batch(batch) if batch.saved() != batch.outcomes.len() => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    })
}

fn announce(request: &Request) -> Result<(), Box<dyn Error>> {
    if let Request::Benchmark { area, seeds, .. } = request {
        eprintln!("Java 26.4 normal Overworld terrain and checksum only. No save will be written.");
        eprintln!(
            "{} chunks per world    Seeds {:?}",
            area.plan()?.chunk_count(),
            seeds
        );
    }
    if let Request::Create(job) = request {
        eprintln!(
            "Experimental Java 26.4 {} Overworld. Partial vanilla parity. Seed {}",
            job.preset, job.seed
        );
    }
    if let Request::Batch(batch) = request {
        eprintln!("Experimental Java 26.4 saves. Partial vanilla parity.");
        for (i, job) in batch.worlds.iter().enumerate() {
            eprintln!(
                "World {}    {}    Seed {}",
                i + 1,
                job.world.display(),
                job.seed
            );
        }
    }
    if let Request::Maintenance(job) = request {
        use action::maintenance::{Mode, Request as Maintenance};
        if let Maintenance::Expand {
            confirm: Some(_), ..
        } = job
        {
            eprintln!(
                "Experimental expansion. Keep the world stopped and an independent backup available. Seams are possible."
            );
        } else if matches!(
            job,
            Maintenance::Edit {
                mode: Mode::Apply(_),
                ..
            } | Maintenance::Recover(_)
        ) {
            eprintln!(
                "Maintenance requested. Keep the world stopped and an independent backup available."
            );
        }
    }
    Ok(())
}

/// Parse the process arguments and run the requested command.
///
/// Reports and help go to standard output. Progress and diagnostics go to
/// standard error. Returns status 0 for success, 1 for a failed operation
/// or 2 for a usage error. The caller controls process termination.
#[must_use = "return this status from the CLI launcher"]
pub fn run() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let failure = error.use_stderr();
            if error.print().is_err() {
                return ExitCode::FAILURE;
            }
            return if failure {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    match execute(cli) {
        Ok(status) => status,
        Err(message) => {
            if message.downcast_ref::<action::Error>().is_some_and(|e| {
                !matches!(
                    e,
                    action::Error::Plan(_)
                        | action::Error::Selection(_)
                        | action::Error::Page { .. }
                )
            }) {
                eprintln!("{message}");
                return ExitCode::FAILURE;
            }
            eprintln!("{message}. Run crabgen --help for usage.");
            ExitCode::from(2)
        }
    }
}
