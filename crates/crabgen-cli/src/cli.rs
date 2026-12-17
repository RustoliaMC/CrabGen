//! Command-line interface for the `CrabGen` library.

mod expansion;
mod inspection;
mod maintenance;
mod selection;
mod settings;

use clap::{Args, Parser, Subcommand};
use crabgen_app::{
    action::{self, Request},
    benchmark, create,
    profile::{Dimension, Preset},
    seed::SeedInput,
    selection::{Selection, Shape, Size},
};
use selection::PlanArgs;
use std::{error::Error, num::NonZeroUsize, path::PathBuf};

/// Plan, create and inspect Minecraft Java Edition worlds offline.
#[derive(Debug, Parser)]
#[command(
    name = "crabgen",
    version,
    about = "Plan, create and inspect Minecraft Java Edition worlds offline",
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Count chunks intersecting a selection. No files are written.
    #[command(after_help = "Example: crabgen plan 512 16384 16384 --seed 12345")]
    Plan(PlanArgs),
    /// Create an experimental Java 26.4 save. New directory only.
    #[command(
        after_help = "Partial vanilla parity. Maximum 32 chunks per axis including intersecting edges.\nThe parent must exist on a local filesystem with hard links. Unsupported placements abort.\nExample: crabgen create my-world 512 --data test/runs/data-dev/26.4 --seed 0 --threads 4"
    )]
    Create(Box<CreateArgs>),
    /// Generate independent saves in one shared CPU pool.
    #[command(
        after_help = "Use -- followed by one or more complete create commands separated by --next.\nEach destination must be new. Estimate limits govern admission, not OS memory.\nExample: crabgen batch --threads 4 -- create a 64 --data cache --seed 0 --next create b 64 --data cache --seed 1"
    )]
    Batch(BatchArgs),
    /// Measure normal 26.4 Overworld terrain in memory. No save is created.
    #[command(
        after_help = "Excludes structures, decoration, lighting, entities and saving.\nExample: crabgen benchmark 512 16384 16384 --seed 12345 --data test/runs/data-dev/26.4 --threads 4"
    )]
    Benchmark(BenchmarkArgs),
    /// Read stopped 26.4 metadata, inventory stores or scan a selection.
    #[command(
        after_help = "Examples:\n  crabgen inspect world\n  crabgen inspect world --inventory --dimension nether\n  crabgen inspect world --scan --region -1 0\n  crabgen inspect world --scan --shape circle --radius 10c --spawn"
    )]
    Inspect(Box<inspection::InspectArgs>),
    /// Preview filling unfinished chunks in one stopped world. Back up before confirming.
    #[command(
        after_help = "Inherits Java 26.4 settings. Keep the world stopped. Existing full chunks are preserved. Seams are possible.\nExample: crabgen expand world --side 128 --center -512 0 --data cache --threads 2"
    )]
    Expand(Box<expansion::Expand>),
    /// Preview removal of full chunks outside a selection. Back up before any confirmed trim.
    #[command(
        after_help = "Keep Minecraft and other writers stopped. A confirmed trim also removes matching entities and POI.\nExample: crabgen trim world --shape circle --radius 5k --spawn --max-inhabited-time 0"
    )]
    Trim(Box<maintenance::Trim>),
    /// Preview compaction of all region stores in a dimension. Back up before confirming.
    #[command(
        after_help = "Keep Minecraft and other writers stopped. Review the preview before applying its approval token.\nExample: crabgen compact world --dimension nether --dry-run"
    )]
    Compact(maintenance::Edit),
    /// Check for interrupted maintenance or expansion. Use --confirm-recovery to resolve it.
    #[command(
        after_help = "Keep the world stopped and back up the save. Recovery retires the old request. Review a new preview for remaining work."
    )]
    Recover(maintenance::Recover),
    /// Check selected full records without writing.
    Verify {
        /// Stopped vanilla 26.4 world directory.
        world: PathBuf,
        #[command(flatten)]
        square: Square,
        #[command(flatten)]
        outline: Outline,
        /// Expected signed 64-bit seed.
        #[arg(long, allow_negative_numbers = true)]
        seed: i64,
        /// Dimension to read (`overworld`, `nether` or `end`).
        #[arg(long, default_value_t = Dimension::default())]
        dimension: Dimension,
        /// Expected preset (`normal`, `large_biomes`, `amplified` or `superflat`).
        #[arg(long, default_value_t = Preset::default())]
        preset: Preset,
        /// Expect structures to be disabled (enabled by default).
        #[arg(long)]
        no_structures: bool,
    },
    /// List known game versions and available capabilities.
    Versions,
}

#[derive(Debug, Clone, Copy, Args)]
struct Square {
    /// Full side or X width in blocks, greater than zero.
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
struct CreateArgs {
    /// New world directory. Reject even an empty existing folder.
    world: PathBuf,
    #[command(flatten)]
    square: Square,
    #[command(flatten)]
    outline: Outline,
    /// Display name in the level metadata.
    #[arg(long, default_value = "CrabGen world")]
    name: String,
    /// Local 26.4 cache directory prepared with registry reports.
    #[arg(long, value_name = "PATH")]
    data: PathBuf,
    /// Signed number or text. Blank chooses a random seed.
    #[arg(
        long,
        allow_negative_numbers = true,
        required_unless_present = "random_seed",
        conflicts_with = "random_seed",
        value_name = "VALUE"
    )]
    seed: Option<String>,
    /// Choose one random seed and print its value.
    #[arg(long)]
    random_seed: bool,
    /// Stock Overworld preset (`normal`, `large_biomes`, `amplified` or `superflat`).
    #[arg(long, default_value_t = Preset::default())]
    preset: Preset,
    /// Disable structure generation.
    #[arg(long)]
    no_structures: bool,
    /// Also generate a Nether selection using Nether block coordinates.
    #[arg(
        long,
        value_names = ["SIDE", "X", "Z"],
        num_args = 3,
        allow_negative_numbers = true,
        action = clap::ArgAction::Set
    )]
    nether: Option<Vec<i32>>,
    /// Nether outline. Defaults to square.
    #[arg(long, requires = "nether")]
    nether_shape: Option<Shape>,
    /// Z length in Nether blocks for rectangle or ellipse. Defaults to the side.
    #[arg(long, requires = "nether")]
    nether_depth: Option<u32>,
    /// Also generate an End selection using End block coordinates.
    #[arg(
        long,
        value_names = ["SIDE", "X", "Z"],
        num_args = 3,
        allow_negative_numbers = true,
        action = clap::ArgAction::Set
    )]
    end: Option<Vec<i32>>,
    /// End outline. Defaults to square.
    #[arg(long, requires = "end")]
    end_shape: Option<Shape>,
    /// Z length in End blocks for rectangle or ellipse. Defaults to the side.
    #[arg(long, requires = "end")]
    end_depth: Option<u32>,
    /// Start spawn search in the center chunk instead of at the vanilla climate origin.
    #[arg(long)]
    spawn_at_center: bool,
    #[command(flatten)]
    settings: settings::Settings,
    /// Positive worker limit capped by available CPUs.
    #[arg(long, default_value_t = benchmark::available_threads())]
    threads: NonZeroUsize,
}

#[derive(Debug, Args)]
struct BatchArgs {
    /// Shared worker limit, capped by available CPUs.
    #[arg(long, default_value_t = create::batch::Budget::default().threads)]
    threads: NonZeroUsize,
    /// Maximum simultaneous worlds, also limited by workers and memory.
    #[arg(long, default_value_t = create::batch::Budget::default().jobs)]
    jobs: NonZeroUsize,
    /// Estimated working sets admitted together in MiB.
    #[arg(long, default_value_t = create::batch::Budget::default().memory_mib)]
    memory_mib: NonZeroUsize,
    /// Maximum simultaneous write and readback operations.
    #[arg(long, default_value_t = create::batch::Budget::default().writers)]
    writers: NonZeroUsize,
    /// Create commands separated by --next.
    #[arg(last=true, required=true, num_args=1..,value_name="CREATE")]
    commands: Vec<std::ffi::OsString>,
}

impl BatchArgs {
    fn request(&self) -> Result<Request, Box<dyn Error>> {
        let mut worlds = Vec::new();
        for tokens in self.commands.split(|s| s == "--next") {
            if tokens.first().is_none_or(|s| s != "create") {
                return Err("Each batch entry must begin with create".into());
            }
            let nested = Cli::try_parse_from(
                std::iter::once(std::ffi::OsString::from("crabgen")).chain(tokens.iter().cloned()),
            )?;
            let Some(Request::Create(world)) = nested.request()? else {
                return Err("Only create commands can be batched".into());
            };
            worlds.push(world);
        }
        let budget = create::batch::Budget {
            threads: self.threads,
            jobs: self.jobs,
            memory_mib: self.memory_mib,
            writers: self.writers,
        };
        Ok(Request::Batch(create::batch::Request { worlds, budget }))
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

#[derive(Debug, Clone, Copy, Args)]
struct Outline {
    /// Square (default), rectangle, circle, ellipse, triangle, diamond, pentagon, hexagon or star.
    #[arg(long, default_value_t=Shape::Square)]
    shape: Shape,
    /// Full Z length in blocks for rectangle or ellipse. Defaults to the side.
    #[arg(long)]
    depth: Option<u32>,
}

impl Outline {
    fn resolve(self, area: action::Square) -> Result<Selection, Box<dyn Error>> {
        if self.depth.is_some() && !self.shape.independent_axes() {
            return Err("Use depth only with a rectangle or ellipse".into());
        }
        Ok(Selection::centered(
            self.shape,
            area.center,
            Size::Dimensions([area.side, self.depth.unwrap_or(area.side)]),
        )?)
    }
}

fn additional(
    values: Option<&[i32]>,
    shape: Option<Shape>,
    depth: Option<u32>,
) -> Result<Option<Selection>, Box<dyn Error>> {
    match values {
        None => Ok(None),
        Some(&[side, x, z]) if side > 0 => {
            let outline = Outline {
                shape: shape.unwrap_or_default(),
                depth,
            };
            outline
                .resolve(action::Square {
                    side: side.cast_unsigned(),
                    center: [x, z],
                })
                .map(Some)
        }
        _ => Err("Use a positive width and center X and Z for each additional dimension".into()),
    }
}

impl Cli {
    /// Resolve arguments into an application request without running it.
    ///
    /// Returns `None` when no subcommand was given. Each random seed is
    /// chosen once during this conversion.
    ///
    /// # Errors
    ///
    /// Returns an error if options conflict, a nested batch command is
    /// invalid, or a selection, world setting or seed cannot be resolved.
    ///
    /// # Examples
    ///
    /// ```
    /// use clap::Parser;
    /// use crabgen_app::action::Request;
    /// use crabgen_cli::Cli;
    ///
    /// let cli = Cli::try_parse_from(["crabgen", "versions"])?;
    /// assert!(matches!(cli.request()?, Some(Request::Versions)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn request(self) -> Result<Option<Request>, Box<dyn Error>> {
        let Some(command) = self.command else {
            return Ok(None);
        };
        Ok(Some(match command {
            Command::Plan(args) => args.request()?,
            Command::Batch(args) => args.request()?,
            Command::Create(args) => Request::Create(create::Request {
                area: args.outline.resolve(args.square.into())?,
                world: args.world,
                name: args.name,
                seed: args
                    .seed
                    .as_deref()
                    .map_or(SeedInput::Random, SeedInput::parse)
                    .resolve()?,
                preset: args.preset,
                nether: additional(args.nether.as_deref(), args.nether_shape, args.nether_depth)?,
                end: additional(args.end.as_deref(), args.end_shape, args.end_depth)?,
                options: args.settings.options()?,
                spawn: args.settings.spawn(args.spawn_at_center)?,
                structures: !args.no_structures,
                data: args.data,
                threads: args.threads,
            }),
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
            Command::Inspect(args) => args.request()?,
            Command::Expand(args) => args.request()?,
            Command::Trim(args) => args.request()?,
            Command::Compact(args) => args.request(action::maintenance::Change::Compact),
            Command::Recover(args) => args.request(),
            Command::Verify {
                world,
                square,
                outline,
                seed,
                dimension,
                preset,
                no_structures,
            } => Request::Verify {
                world,
                area: outline.resolve(square.into())?,
                seed,
                dimension,
                preset,
                structures: !no_structures,
            },
            Command::Versions => Request::Versions,
        }))
    }
}
