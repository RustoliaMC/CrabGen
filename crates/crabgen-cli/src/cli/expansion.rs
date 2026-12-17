//! Expansion inherits stopped-world settings. No creation switches are accepted.
use super::selection::AreaArgs;
use clap::{ArgGroup, Args};
use crabgen_app::{
    action::{
        Request,
        maintenance::{self, Expansion, Token},
    },
    benchmark,
    profile::Dimension,
};
use std::{error::Error, num::NonZeroUsize, path::PathBuf};

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("extent").required(true).args(["side","radius","radii","width","corners","border"])))]
pub(super) struct Expand {
    /// Stopped native Java 26.4 world containing level.dat.
    world: PathBuf,
    /// Prepared 26.4 cache with registry reports. Checked during generation.
    #[arg(long, value_name = "PATH")]
    data: PathBuf,
    /// Native dimension coordinates. No automatic scaling.
    #[arg(long, default_value_t = Dimension::Overworld)]
    dimension: Dimension,
    /// Positive CPU worker limit.
    #[arg(long, default_value_t = benchmark::available_threads())]
    threads: NonZeroUsize,
    /// Show the expansion plan without writing (default).
    #[arg(long)]
    dry_run: bool,
    /// Approve this exact plan, including required support chunks.
    #[arg(long, value_name = "TOKEN", conflicts_with = "dry_run")]
    confirm: Option<Token>,
    #[command(flatten)]
    area: AreaArgs,
}

impl Expand {
    pub(super) fn request(self) -> Result<Request, Box<dyn Error>> {
        let request = Expansion {
            world: self.world,
            data: self.data,
            dimension: self.dimension,
            threads: self.threads,
            anchor: self.area.anchor(None, [0, 0])?,
            adjustment: self.area.adjustment(),
        };
        Ok(Request::Maintenance(maintenance::Request::Expand {
            request,
            confirm: self.confirm,
        }))
    }
}
