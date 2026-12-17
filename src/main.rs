//! Command-line interface for planning a square world.

use crabgen::ChunkPlan;
use std::{env, process::ExitCode};

const HELP: &str = "CrabGen — square world planner

Usage: crabgen plan <side> [<center-x> <center-z>]

All distances are in blocks. The center defaults to (0, 0).
Example: crabgen plan 512 16384 16384";

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help") => println!("{HELP}"),
        Some("-V" | "--version") => println!("CrabGen {}", env!("CARGO_PKG_VERSION")),
        Some("plan") if matches!(args.len(), 2 | 4) => {
            let side = args[1]
                .parse()
                .map_err(|_| "Expected a positive side length")?;
            let (x, z) = if args.len() == 4 {
                (
                    args[2].parse().map_err(|_| "Invalid center X")?,
                    args[3].parse().map_err(|_| "Invalid center Z")?,
                )
            } else {
                (0, 0)
            };
            let plan = ChunkPlan::square(side, x, z)?;
            println!("{side} × {side} blocks centered at ({x}, {z})");
            println!("Chunk X {:?}    Chunk Z {:?}", plan.x(), plan.z());
            println!("{} chunks", plan.chunk_count());
        }
        _ => return Err("Expected 'plan <side> [<center-x> <center-z>]'".into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}. Run crabgen --help for usage.");
            ExitCode::from(2)
        }
    }
}
