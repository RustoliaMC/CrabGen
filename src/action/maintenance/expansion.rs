//! One selected expansion, shared by both interfaces.
use super::{
    Adjustment, Anchor, Cancellation, Dimension, Error, NonZeroUsize, PathBuf, Progress, Report,
    Stage, Token, fmt, stopped,
};
use crate::{
    expand,
    save::{SaveError, inherit::Settings},
    selection::Selection,
};

/// Expansion inputs before resolving a saved anchor. Always inherit the
/// world's generation settings. No override is accepted here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expansion {
    /// Root of the stopped 26.4 world.
    pub world: PathBuf,
    /// Prepared local cache for generation.
    pub data: PathBuf,
    /// Dimension to expand.
    pub dimension: Dimension,
    /// Explicit shape, saved spawn or saved world border.
    pub anchor: Anchor,
    /// Optional change in block extents.
    pub adjustment: Adjustment,
    /// Requested CPU budget.
    pub threads: NonZeroUsize,
}

/// A reviewed read-only plan. Keep the original request for approval checks.
#[derive(Clone, Debug)]
pub struct ExpansionPreview {
    /// Exact unresolved inputs used by the CLI and desktop form.
    pub request: Expansion,
    /// Selected target chunks in the dimension's own coordinates.
    pub area: Selection,
    /// Coverage, inherited settings and publication token.
    pub plan: expand::Preview,
}

impl ExpansionPreview {
    /// Return an approval token only when the selection has unfinished targets.
    #[must_use]
    pub const fn token(&self) -> Option<Token> {
        if self.plan.needs_work() {
            Some(Token(self.plan.token))
        } else {
            None
        }
    }
}

impl fmt::Display for ExpansionPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, z] = self.area.center();
        let [width, depth] = self.area.dimensions();
        writeln!(f, "Expansion dry run · {}", self.request.world.display())?;
        writeln!(
            f,
            "{} · {width} × {depth} blocks centered at ({x}, {z})",
            self.area.shape()
        )?;
        writeln!(
            f,
            "Cache {} · {} workers",
            self.request.data.display(),
            self.request.threads
        )?;
        if self.plan.needs_work() {
            writeln!(
                f,
                "Terrain and structures may have seams. Approval includes support chunks."
            )?;
        }
        self.plan.fmt(f)
    }
}

impl Expansion {
    pub(super) fn execute(
        self,
        confirm: Option<Token>,
        stop: &Cancellation,
        mut publish: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        if confirm.is_none() {
            publish(Progress::Maintenance(Stage::Preview));
        }
        stopped(stop)?;
        // Resolve saved anchors from the same strict profile used by expansion,
        // including checks for links and unsupported border transitions.
        let saved = || Settings::preview(&self.world, self.dimension).map_err(expand::Error::from);
        let area = match self.anchor {
            Anchor::Area(area) => area,
            Anchor::Spawn { shape, size } => {
                let spawn = saved()?.spawn();
                if spawn.dimension != self.dimension {
                    return Err(SaveError::Field(
                        "Data.spawn.dimension (must match selected dimension)",
                    )
                    .into());
                }
                Selection::spawn(shape, spawn.position, size)?
            }
            Anchor::Border(shape) => {
                let border = saved()?.border();
                Selection::border(shape, border.center(), border.size())?
            }
        };
        let area = self.adjustment.apply(area)?;
        let job = expand::Request {
            world: self.world.clone(),
            data: self.data.clone(),
            dimension: self.dimension,
            threads: self.threads,
            area,
        };
        if let Some(token) = confirm {
            stopped(stop)?;
            let saved = job.apply(token.0, stop, |stage| {
                publish(Progress::Maintenance(Stage::Expanding(stage)));
            })?;
            // A late stop must not suppress committed progress.
            return Ok(Report::Expanded(saved));
        }
        let plan = job.preview(stop)?;
        stopped(stop)?;
        Ok(Report::ExpansionPreview(Box::new(ExpansionPreview {
            request: self,
            area,
            plan,
        })))
    }
}
