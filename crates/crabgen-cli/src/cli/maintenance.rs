//! Maintenance stays read-only unless an explicit confirmation is present.
use super::selection::AreaArgs;
use clap::{ArgGroup, Args};
use crabgen_app::{
    action::{
        Request,
        maintenance::{self, Change, Mode, Token},
    },
    profile::Dimension,
    save::maintenance::Side,
};
use std::{error::Error, num::NonZeroUsize, path::PathBuf};

#[derive(Debug, Args)]
pub(super) struct Edit {
    /// Stopped native 26.4 world directory.
    world: PathBuf,
    /// One native dimension (overworld, nether or end).
    #[arg(long,default_value_t=Dimension::Overworld)]
    dimension: Dimension,
    /// Show the proposed changes without writing (default).
    #[arg(long)]
    dry_run: bool,
    /// Print exact affected chunks for this group of region files, starting at 1.
    #[arg(long)]
    page: Option<NonZeroUsize>,
    /// Apply ALL groups only if the full current preview token matches.
    #[arg(long,value_name="TOKEN",conflicts_with_all=["dry_run","page"])]
    confirm: Option<Token>,
}

impl Edit {
    pub(super) fn request(self, change: Change) -> Request {
        let mode = match self.confirm {
            None => Mode::Preview(self.page.unwrap_or(NonZeroUsize::MIN)),
            Some(token) => Mode::Apply(token),
        };
        Request::Maintenance(maintenance::Request::Edit {
            world: self.world,
            dimension: self.dimension,
            change,
            mode,
        })
    }
}

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("extent").required(true).args(["side","radius","radii","width","corners","border"])))]
pub(super) struct Trim {
    #[command(flatten)]
    edit: Edit,
    /// Remove eligible full chunks outside the selected shape (default).
    #[arg(long, conflicts_with = "inside")]
    outside: bool,
    /// Remove eligible full chunks inside the selected shape.
    #[arg(long)]
    inside: bool,
    /// Include only chunks with known inhabited time at or below this many ticks (default 0).
    #[arg(long, value_name = "TICKS")]
    max_inhabited_time: Option<u64>,
    /// Disable the time filter, including chunks with unknown inhabited time.
    #[arg(long, conflicts_with = "max_inhabited_time")]
    all_inhabited: bool,
    #[command(flatten)]
    area: AreaArgs,
}

impl Trim {
    pub(super) fn request(self) -> Result<Request, Box<dyn Error>> {
        let change = Change::Trim {
            anchor: self.area.anchor(None, [0, 0])?,
            adjustment: self.area.adjustment(),
            side: if self.inside {
                Side::Inside
            } else {
                Side::Outside
            },
            max_inhabited_time: (!self.all_inhabited)
                .then_some(self.max_inhabited_time.unwrap_or_default()),
        };
        Ok(self.edit.request(change))
    }
}

#[derive(Debug, Args)]
pub(super) struct Recover {
    /// Stopped native 26.4 world directory.
    world: PathBuf,
    /// Only report whether a transaction is pending (default).
    #[arg(long, conflicts_with = "confirm_recovery")]
    dry_run: bool,
    /// Resolve the interrupted transaction. Never starts remaining work.
    #[arg(long)]
    confirm_recovery: bool,
}

impl Recover {
    pub(super) fn request(self) -> Request {
        Request::Maintenance(if self.confirm_recovery {
            maintenance::Request::Recover(self.world)
        } else {
            maintenance::Request::Pending(self.world)
        })
    }
}
