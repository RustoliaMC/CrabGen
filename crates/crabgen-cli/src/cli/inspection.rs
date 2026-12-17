//! Preserve plain metadata inspection and require an explicit record scan.
use super::selection::AreaArgs;
use clap::{ArgGroup, Args};
use crabgen_app::{
    action::{
        Request,
        inspection::{self, Scope},
    },
    profile::Dimension,
};
use std::{error::Error, path::PathBuf};

#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("extent").args(["region","side","radius","radii","width","corners","border"])
))]
pub(super) struct InspectArgs {
    /// Stopped directory containing level.dat.
    world: PathBuf,
    /// Inventory all allocated records, across all dimensions by default.
    #[arg(long, conflicts_with = "scan")]
    inventory: bool,
    /// Scan an explicit region or a named plan selection. Defaults to the Overworld.
    #[arg(long, requires = "extent")]
    scan: bool,
    /// Signed region coordinates from r.X.Z.mca, selecting its 32 × 32 chunks.
    #[arg(
        long,
        num_args = 2,
        value_names = ["X", "Z"],
        allow_negative_numbers = true,
        action = clap::ArgAction::Set
    )]
    region: Option<Vec<i32>>,
    /// Dimension to inspect (overworld, nether or end).
    #[arg(long)]
    dimension: Option<Dimension>,
    /// Examples per group and dimension (0 to 64, default 8). Use 0 for totals only.
    #[arg(long,value_parser=clap::value_parser!(u8).range(0..=i64::from(inspection::MAX_LIMIT)))]
    limit: Option<u8>,
    #[command(flatten)]
    area: AreaArgs,
}

impl InspectArgs {
    pub(super) fn request(self) -> Result<Request, Box<dyn Error>> {
        let dimension = self.dimension.unwrap_or_default();
        let scope = if self.scan {
            if let Some(&[x, z]) = self.region.as_deref() {
                if self.area != AreaArgs::default() {
                    return Err("--region cannot be combined with selection options".into());
                }
                inspection::region([x, z])?;
                Scope::Region {
                    dimension,
                    position: [x, z],
                }
            } else {
                let anchor = self.area.anchor(None, [0, 0])?;
                Scope::Scan {
                    dimension,
                    anchor,
                    adjustment: self.area.adjustment(),
                }
            }
        } else {
            if self.region.is_some() || self.area != AreaArgs::default() {
                return Err("Region and shape options require --scan".into());
            }
            if !self.inventory {
                if self.limit.is_some() || self.dimension.is_some() {
                    return Err("Use --inventory or --scan with --dimension or --limit".into());
                }
                return Ok(Request::Inspect(self.world));
            }
            Scope::Inventory(self.dimension)
        };
        Ok(Request::Inspection(inspection::Request {
            world: self.world,
            scope,
            limit: self.limit.unwrap_or(inspection::DEFAULT_LIMIT),
        }))
    }
}
