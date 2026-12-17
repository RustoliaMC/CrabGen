//! Convert plan arguments into resolved geometry or a read-only save query.
use clap::{ArgGroup, Args};
use crabgen_app::{
    action::{
        self, Request,
        selection::{Adjustment, Anchor, Request as SelectionRequest},
    },
    profile::{Dimension, GameVersion, JAVA_26_4, Preset, WorldSettings},
    seed::SeedInput,
    selection::{Selection, Shape, Size, parse_size},
};
use std::{error::Error, path::PathBuf};

#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("extent")
        .required(true)
        .args(["length", "side", "radius", "radii", "width", "corners", "border"])
))]
pub(super) struct PlanArgs {
    /// Full side in blocks. Sizes accept b, k (1000 blocks) or c (chunks).
    #[arg(value_name = "SIDE")]
    length: Option<String>,
    /// Block X at the center. Supply both coordinates or neither.
    #[arg(allow_negative_numbers = true, requires_all = ["length", "center_z"], conflicts_with_all=["center","spawn"])]
    center_x: Option<i32>,
    /// Block Z at the center. Defaults to the origin.
    #[arg(allow_negative_numbers = true, requires = "center_x")]
    center_z: Option<i32>,
    #[command(flatten)]
    area: AreaArgs,
    #[command(flatten)]
    profile: ProfileArgs,
}

#[derive(Debug, Args, Default, PartialEq, Eq)]
pub(super) struct AreaArgs {
    /// Square (default), rectangle, circle, ellipse, triangle, diamond, pentagon, hexagon or star.
    #[arg(long)]
    shape: Option<Shape>,
    /// Full side as a named option.
    #[arg(long, value_parser = parse_size)]
    side: Option<u32>,
    /// Half the full side.
    #[arg(long, value_parser = parse_size)]
    radius: Option<u32>,
    /// Half the width and depth of a rectangle or ellipse.
    #[arg(
        long,
        num_args = 2,
        value_names = ["X", "Z"],
        value_parser = parse_size,
        action = clap::ArgAction::Set
    )]
    radii: Option<Vec<u32>>,
    /// Full X extent of a rectangle or ellipse.
    #[arg(long, requires = "depth", value_parser = parse_size)]
    width: Option<u32>,
    /// Full Z extent of a rectangle or ellipse.
    #[arg(long, requires = "width", value_parser = parse_size)]
    depth: Option<u32>,
    /// Explicit block center for the selected size.
    #[arg(
        long,
        num_args = 2,
        value_names = ["X", "Z"],
        allow_negative_numbers = true,
        action = clap::ArgAction::Set,
        conflicts_with_all = ["corners", "spawn", "border"]
    )]
    center: Option<Vec<i32>>,
    /// Opposite inclusive blocks in either order.
    #[arg(
        long,
        num_args = 4,
        value_names = ["X1", "Z1", "X2", "Z2"],
        allow_negative_numbers = true,
        action = clap::ArgAction::Set
    )]
    corners: Option<Vec<i32>>,
    /// Use the stopped world's saved spawn as the center.
    #[arg(long, requires = "world", conflicts_with_all = ["corners", "border"])]
    spawn: bool,
    /// Use the selected dimension's stationary border as the framing box.
    #[arg(long, requires = "world")]
    border: bool,
    /// Grow each edge by this distance.
    #[arg(long, value_parser = parse_size, conflicts_with = "contract")]
    expand: Option<u32>,
    /// Shrink each edge by this distance.
    #[arg(long, value_parser = parse_size)]
    contract: Option<u32>,
}

#[derive(Debug, Args)]
struct ProfileArgs {
    /// Read settings and terrain coverage from a stopped Java 26.4 save.
    #[arg(long, conflicts_with_all = ["seed", "random_seed", "game_version", "preset", "no_structures"])]
    world: Option<PathBuf>,
    /// Signed number or text. Blank input requests a random seed.
    #[arg(long, allow_negative_numbers = true, conflicts_with = "random_seed")]
    seed: Option<String>,
    /// Pick a random seed once and show the resolved value.
    #[arg(long)]
    random_seed: bool,
    /// Exact Minecraft version (default 26.4). Requires a seed choice.
    #[arg(long)]
    game_version: Option<GameVersion>,
    /// Overworld (default), nether or end. Requires a seed choice or --world.
    #[arg(long)]
    dimension: Option<Dimension>,
    /// Overworld preset (normal, `large_biomes`, amplified or superflat). Requires a seed choice.
    #[arg(long)]
    preset: Option<Preset>,
    /// Disable structure generation for this plan. Requires a seed choice.
    #[arg(long)]
    no_structures: bool,
}

impl ProfileArgs {
    fn settings(&self) -> Result<Option<(WorldSettings, Dimension)>, Box<dyn Error>> {
        if self.seed.is_none() && !self.random_seed {
            if self.game_version.is_some()
                || self.dimension.is_some()
                || self.preset.is_some()
                || self.no_structures
            {
                return Err("World options require --seed or --random-seed".into());
            }
            return Ok(None);
        }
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
        Ok(Some((settings, self.dimension.unwrap_or_default())))
    }
}

impl AreaArgs {
    pub(super) fn anchor(
        &self,
        length: Option<&str>,
        default_center: [i32; 2],
    ) -> Result<Anchor, Box<dyn Error>> {
        let shape = self.shape.unwrap_or_default();
        if self.border {
            return Ok(Anchor::Border(shape));
        }
        if let Some(&[x, z, x1, z1]) = self.corners.as_deref() {
            return Ok(Anchor::Area(Selection::corners(shape, [x, z], [x1, z1])?));
        }
        let size = if let Some(length) = length {
            Size::Side(parse_size(length)?)
        } else if let Some(side) = self.side {
            Size::Side(side)
        } else if let Some(radius) = self.radius {
            Size::Radius(radius)
        } else if let Some(&[x, z]) = self.radii.as_deref() {
            Size::Radii([x, z])
        } else if let (Some(width), Some(depth)) = (self.width, self.depth) {
            Size::Dimensions([width, depth])
        } else {
            return Err("Specify a complete size or a pair of corners".into());
        };
        if self.spawn {
            return Ok(Anchor::Spawn { shape, size });
        }
        let center = match self.center.as_deref() {
            Some(&[x, z]) => [x, z],
            None => default_center,
            Some(_) => return Err("Expected center X and Z".into()),
        };
        Ok(Anchor::Area(Selection::centered(shape, center, size)?))
    }

    pub(super) fn adjustment(&self) -> Adjustment {
        match (self.expand, self.contract) {
            (Some(n), _) => Adjustment::Expand(n),
            (_, Some(n)) => Adjustment::Contract(n),
            _ => Adjustment::None,
        }
    }
}

impl PlanArgs {
    pub(super) fn request(self) -> Result<Request, Box<dyn Error>> {
        let anchor = self.area.anchor(
            self.length.as_deref(),
            [self.center_x.unwrap_or(0), self.center_z.unwrap_or(0)],
        )?;
        let adjustment = self.area.adjustment();
        if let Some(path) = self.profile.world {
            return Ok(Request::Selection(SelectionRequest::Existing {
                path,
                dimension: self.profile.dimension.unwrap_or_default(),
                anchor,
                adjustment,
            }));
        }
        let Anchor::Area(area) = anchor else {
            return Err("Saved anchors require --world".into());
        };
        let area = adjustment.apply(area)?;
        let world = self.profile.settings()?;
        // Preserve existing square output for scripts using positional
        // numeric arguments, including the seeded plan replay.
        if self.area.shape.is_none()
            && self.area.center.is_none()
            && adjustment == Adjustment::None
            && self
                .length
                .is_some_and(|s| s.bytes().all(|v| v.is_ascii_digit()))
        {
            return Ok(Request::Plan {
                area: action::Square {
                    side: area.dimensions()[0],
                    center: area.center(),
                },
                world,
            });
        }
        Ok(Request::Selection(SelectionRequest::Area { area, world }))
    }
}
