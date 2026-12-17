//! Keep reports bounded to one exact region group, with no live filesystem reads.
use super::{Operation, Preview, Report, Side, Stage, engine, fmt};
use crate::{decorated::Phase, expand::Progress};

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preview => write!(
                f,
                "Reading the stopped world and calculating affected records"
            ),
            Self::Revalidate => write!(f, "Checking approval under exclusive ownership"),
            Self::Committed(p) => write!(
                f,
                "Committed {} of {} groups · {} chunks removed · {} bytes reclaimed",
                p.completed, p.total, p.removed_chunks, p.reclaimed_bytes
            ),
            Self::Expanding(Progress::Generating(phase)) => phase_status(f, "Generating", *phase),
            Self::Expanding(Progress::Replaying(phase)) => {
                phase_status(f, "Checking earlier partial records", *phase)
            }
            Self::Expanding(stage) => stage.fmt(f),
            Self::Recovery => write!(f, "Recovering interrupted work"),
        }
    }
}

fn phase_status(f: &mut fmt::Formatter<'_>, label: &str, phase: Phase) -> fmt::Result {
    write!(f, "{label} · ")?;
    match phase {
        Phase::Prepare => f.write_str("Preparing structure starts"),
        Phase::Terrain => f.write_str("Generating terrain"),
        Phase::Decoration { done, total } => write!(f, "Decorated {done} of {total} columns"),
        Phase::Lighting => f.write_str("Lighting and encoding targets"),
        Phase::Neighbors => f.write_str("Encoding support records"),
    }
}

fn affected(
    f: &mut fmt::Formatter<'_>,
    group: &engine::Group,
    index: usize,
    total: usize,
) -> fmt::Result {
    let stores = group
        .stores
        .iter()
        .map(|store| store.directory())
        .collect::<Vec<_>>()
        .join(", ");
    writeln!(
        f,
        "\nGroup {index}/{total}    {}    Stores {stores}",
        group.region.file_name()
    )?;
    let summary = group.summary;
    writeln!(
        f,
        "External files {}    Reclaimable bytes {}",
        summary.sidecars,
        summary.reclaimed_bytes()
    )?;
    let mut previous = None;
    for (z, lo, hi) in super::super::ranges(group.region, &group.rows) {
        if previous == Some(z) {
            write!(f, ", ")?;
        } else {
            write!(f, "\nChunk Z {z}    X ")?;
            previous = Some(z);
        }
        if lo == hi {
            write!(f, "{lo}")?;
        } else {
            write!(f, "{lo}..={hi}")?;
        }
    }
    if previous.is_some() {
        writeln!(f)?;
    }
    if total > 1 {
        writeln!(f, "Review other groups with --page 1 through {total}.")?;
    }
    Ok(())
}

impl fmt::Display for Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let c = self.plan.summary();
        writeln!(
            f,
            "Dry run · {} · {}",
            self.world.display(),
            self.dimension.label()
        )?;
        writeln!(f, "Dimension folder {}", self.dimension.directory())?;
        match self.operation {
            Operation::Compact => writeln!(f, "Compact every existing region. Keep all chunks.")?,
            Operation::Trim {
                selection,
                side,
                max_inhabited_time,
            } => {
                let side = match side {
                    Side::Inside => "INSIDE",
                    Side::Outside => "OUTSIDE",
                };
                let [x, z] = selection.center();
                let [width, depth] = selection.dimensions();
                writeln!(
                    f,
                    "Trim {side} the {} · {width} × {depth} blocks centered at ({x}, {z})",
                    selection.shape()
                )?;
                if let Some(limit) = max_inhabited_time {
                    writeln!(
                        f,
                        "Inhabited time ≤ {limit} ticks    Kept with unknown time {}",
                        c.unknown_time
                    )?;
                } else {
                    writeln!(
                        f,
                        "No inhabited-time filter. Player changes may be deleted."
                    )?;
                }
            }
        }
        writeln!(
            f,
            "Groups {}    Files {}    Terrain chunks {}    Records {}",
            c.groups, c.files, c.chunks, c.records
        )?;
        writeln!(
            f,
            "Full chunks to delete {}    Total records to delete {}    Partial chunks kept {}",
            c.removed_chunks, c.deletions, c.partial
        )?;
        writeln!(
            f,
            "{} → {} bytes    Estimated reclaimable {} bytes",
            c.before_bytes,
            c.after_bytes,
            c.reclaimed_bytes()
        )?;
        if self.plan.groups().is_empty() {
            return write!(f, "Nothing to change. No files written.");
        }
        writeln!(
            f,
            "Keep the world stopped and make an independent backup before applying."
        )?;
        let Some(group) = self.plan.groups().get(self.page.get() - 1) else {
            return write!(
                f,
                "Choose a group from 1 through {}.",
                self.plan.groups().len()
            );
        };
        affected(f, group, self.page.get(), self.plan.groups().len())?;
        writeln!(
            f,
            "\nApproval covers ALL groups. Review the full plan before using --confirm."
        )?;
        write!(f, "Approval token {}", self.token())
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preview(preview) => preview.fmt(f),
            Self::ExpansionPreview(preview) => preview.fmt(f),
            Self::Expanded(report) if !report.completed() => write!(
                f,
                "{report}\nCommitted groups stay saved. Check recovery before previewing remaining work."
            ),
            Self::Expanded(report) => report.fmt(f),
            Self::ExpansionPending(world) => write!(
                f,
                "Pending expansion in {}. Keep the world stopped and back it up. Confirm recovery to resolve only the interrupted transaction.",
                world.display()
            ),
            Self::ExpansionRecovered(None) => write!(
                f,
                "Expansion recovery finished. No committed progress to report. Preview remaining work again."
            ),
            Self::ExpansionRecovered(Some(p)) => write!(
                f,
                "Recovered interrupted {} expansion. Completed {} of {} groups · {} inserted · {} advanced · {} full chunks preserved.\nReview a new preview before any remaining work.",
                p.dimension, p.completed, p.total, p.inserted, p.promoted, p.skipped_full
            ),
            Self::Pending {
                world,
                pending: true,
            } => write!(
                f,
                "Pending transaction in {}. Keep the world stopped, back up the save and confirm recovery. Other writers' transactions require their original writer.",
                world.display()
            ),
            Self::Pending { pending: false, .. } => {
                write!(f, "No pending maintenance or expansion. No files changed.")
            }
            Self::Recovered(None) => write!(
                f,
                "Recovery check complete. No committed progress to report."
            ),
            Self::Recovered(Some(p)) => write!(
                f,
                "Recovered interrupted maintenance. {}\nReview a new preview before any remaining work.",
                Stage::Committed(*p)
            ),
            Self::Applied(p) if p.total == 0 => write!(f, "Nothing to change. No files written."),
            Self::Applied(p) if self.interrupted() => write!(
                f,
                "Stopped before completion. {}\nReview a fresh preview for remaining work.",
                Stage::Committed(*p)
            ),
            Self::Applied(p) => write!(f, "Maintenance complete. {}", Stage::Committed(*p)),
        }
    }
}
