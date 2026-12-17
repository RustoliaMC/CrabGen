//! Command-line interface for the `CrabGen` library.

use clap::{Args, CommandFactory, Parser, Subcommand};
use crabgen::{
    ChunkPlan,
    profile::{Dimension, GameVersion, JAVA_26_4, Preset, VERSIONS, WorldSettings},
    save,
    seed::SeedInput,
};
use std::{error::Error, path::PathBuf, process::ExitCode};

#[derive(Debug, Parser)]
#[command(
    name = "crabgen",
    version,
    about = "Plan and inspect Minecraft Java Edition worlds offline",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Count chunks intersecting a square. No files are written.
    #[command(after_help = "Example: crabgen plan 512 16384 16384 --seed 12345")]
    Plan(PlanArgs),
    /// Read the metadata of a stopped vanilla 26.4 normal Overworld.
    Inspect {
        /// Directory containing level.dat.
        world: PathBuf,
    },
    /// Check a square of saved normal Overworld records without writing.
    Verify {
        /// Stopped vanilla 26.4 world directory.
        world: PathBuf,
        #[command(flatten)]
        square: Square,
        /// Expected signed 64-bit seed.
        #[arg(long, allow_negative_numbers = true)]
        seed: i64,
        /// Expect structures to be disabled (enabled by default).
        #[arg(long)]
        no_structures: bool,
    },
    /// List known game versions and available capabilities.
    Versions,
}

#[derive(Debug, Args)]
struct Square {
    /// Full side in blocks, greater than zero.
    side: u32,
    /// Block X at the center. Supply both coordinates or neither.
    #[arg(allow_negative_numbers = true, requires = "center_z")]
    center_x: Option<i32>,
    /// Block Z at the center. Defaults to the origin.
    #[arg(allow_negative_numbers = true, requires = "center_x")]
    center_z: Option<i32>,
}

#[derive(Debug, Args)]
struct PlanArgs {
    #[command(flatten)]
    square: Square,
    /// Signed number or text. Blank input requests a random seed.
    #[arg(long, allow_negative_numbers = true, conflicts_with = "random_seed")]
    seed: Option<String>,
    /// Pick a random seed once and show the resolved value.
    #[arg(long)]
    random_seed: bool,
    /// Exact Minecraft version (default 26.4). Requires a seed choice.
    #[arg(long)]
    game_version: Option<GameVersion>,
    /// overworld (default), nether or end. Requires a seed choice.
    #[arg(long)]
    dimension: Option<Dimension>,
    /// Overworld preset (normal, `large_biomes`, amplified or superflat). Requires a seed choice.
    #[arg(long)]
    preset: Option<Preset>,
    /// Disable structure generation for this plan. Requires a seed choice.
    #[arg(long)]
    no_structures: bool,
}

impl PlanArgs {
    fn plan(&self) -> Result<(), Box<dyn Error>> {
        let Square {
            side,
            center_x,
            center_z,
        } = self.square;
        let (x, z) = (center_x.unwrap_or(0), center_z.unwrap_or(0));
        let (coverage, world) = if self.seed.is_some() || self.random_seed {
            let settings = WorldSettings {
                version: self.game_version.unwrap_or(JAVA_26_4),
                seed: self
                    .seed
                    .as_deref()
                    .map_or(SeedInput::Random, SeedInput::parse)
                    .resolve()?,
                preset: self.preset.unwrap_or_default(),
                structures: !self.no_structures,
            };
            let dimension = self.dimension.unwrap_or_default();
            let plan = settings.square(dimension, side, x, z)?;
            (plan.chunks, Some((settings, dimension)))
        } else {
            if self.game_version.is_some()
                || self.dimension.is_some()
                || self.preset.is_some()
                || self.no_structures
            {
                return Err("World options require --seed or --random-seed".into());
            }
            (ChunkPlan::square(side, x, z)?, None)
        };
        println!("{side} × {side} blocks centered at ({x}, {z})");
        println!("Chunk X {:?}    Chunk Z {:?}", coverage.x(), coverage.z());
        println!("{} chunks", coverage.chunk_count());
        if let Some((settings, dimension)) = world {
            println!(
                "Java {} (DataVersion {})",
                settings.version,
                settings.version.data_version()
            );
            println!("Seed {}    Dimension {dimension}", settings.seed);
            println!(
                "Overworld preset {}    Structures {}",
                settings.preset, settings.structures
            );
        }
        Ok(())
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    match cli.command {
        None => Cli::command().print_help()?,
        Some(Command::Plan(args)) => args.plan()?,
        Some(Command::Inspect { world }) => {
            let settings = save::inspect(&world)?.settings;
            println!(
                "Java {} (DataVersion {})",
                settings.version,
                settings.version.data_version()
            );
            println!(
                "Seed {}    Overworld preset {}    Structures {}",
                settings.seed, settings.preset, settings.structures
            );
        }
        Some(Command::Verify {
            world,
            square,
            seed,
            no_structures,
        }) => {
            let settings = WorldSettings {
                structures: !no_structures,
                ..WorldSettings::normal(seed)
            };
            let coverage = ChunkPlan::square(
                square.side,
                square.center_x.unwrap_or(0),
                square.center_z.unwrap_or(0),
            )?;
            let counts = save::verify(&world, settings, &coverage)?;
            println!(
                "Verified {} full Overworld chunks, {} entity records and {} POI records",
                counts.terrain, counts.entities, counts.poi
            );
        }
        Some(Command::Versions) => {
            for version in VERSIONS {
                println!(
                    "Java {version} (DataVersion {})    plan all dimensions, inspect and verify normal Overworld saves",
                    version.data_version()
                );
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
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
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            if message.is::<save::SaveError>() {
                eprintln!("{message}");
                return ExitCode::FAILURE;
            }
            eprintln!("{message}. Run crabgen --help for usage.");
            ExitCode::from(2)
        }
    }
}
