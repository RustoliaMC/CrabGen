//! Command-line interface for the `CrabGen` library.

use clap::{Args, Parser, Subcommand};
use crabgen::{
    action::{self, Request},
    benchmark,
    profile::{Dimension, GameVersion, JAVA_26_4, Preset, WorldSettings},
    seed::SeedInput,
};
use std::{error::Error, num::NonZeroUsize, path::PathBuf};

#[derive(Debug, Parser)]
#[command(
    name = "crabgen",
    version,
    about = "Plan worlds, measure terrain generation and inspect Minecraft Java Edition saves offline",
    disable_help_subcommand = true
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Count chunks intersecting a square. No files are written.
    #[command(after_help = "Example: crabgen plan 512 16384 16384 --seed 12345")]
    Plan(PlanArgs),
    /// Measure normal 26.4 Overworld terrain in memory. No save is created.
    #[command(
        after_help = "Excludes structures, decoration, lighting, entities and saving.\nExample: crabgen benchmark 512 16384 16384 --seed 12345 --data test/runs/data-dev/26.4 --threads 4"
    )]
    Benchmark(BenchmarkArgs),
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

#[derive(Debug, Clone, Copy, Args)]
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

impl From<Square> for action::Square {
    fn from(square: Square) -> Self {
        Self {
            side: square.side,
            center: [square.center_x.unwrap_or(0), square.center_z.unwrap_or(0)],
        }
    }
}

#[derive(Debug, Args)]
struct BenchmarkArgs {
    #[command(flatten)]
    square: Square,
    /// Local 26.4 cache directory prepared with registry reports.
    #[arg(long, value_name = "PATH")]
    data: PathBuf,
    /// Signed number or text. Repeat for multiple worlds. Blank chooses a random seed.
    #[arg(
        long,
        allow_negative_numbers = true,
        required_unless_present = "random_seed",
        conflicts_with = "random_seed",
        value_name = "VALUE"
    )]
    seed: Vec<String>,
    /// Choose one random seed and print its value.
    #[arg(long)]
    random_seed: bool,
    /// Positive worker limit shared across seeds. Capped by available CPUs and work.
    #[arg(long, default_value_t = benchmark::available_threads())]
    threads: NonZeroUsize,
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
    fn request(&self) -> Result<Request, Box<dyn Error>> {
        let world = if self.seed.is_some() || self.random_seed {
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
            Some((settings, dimension))
        } else {
            if self.game_version.is_some()
                || self.dimension.is_some()
                || self.preset.is_some()
                || self.no_structures
            {
                return Err("World options require --seed or --random-seed".into());
            }
            None
        };
        Ok(Request::Plan {
            area: self.square.into(),
            world,
        })
    }
}

impl Cli {
    pub(crate) fn request(self) -> Result<Option<Request>, Box<dyn Error>> {
        let Some(command) = self.command else {
            return Ok(None);
        };
        Ok(Some(match command {
            Command::Plan(args) => args.request()?,
            Command::Benchmark(args) => {
                let seeds = if args.random_seed {
                    vec![SeedInput::Random.resolve()?]
                } else {
                    args.seed
                        .iter()
                        .map(|s| SeedInput::parse(s).resolve())
                        .collect::<Result<_, _>>()?
                };
                Request::Benchmark {
                    area: args.square.into(),
                    data: args.data,
                    seeds,
                    threads: args.threads,
                }
            }
            Command::Inspect { world } => Request::Inspect(world),
            Command::Verify {
                world,
                square,
                seed,
                no_structures,
            } => Request::Verify {
                world,
                area: square.into(),
                seed,
                structures: !no_structures,
            },
            Command::Versions => Request::Versions,
        }))
    }
}
