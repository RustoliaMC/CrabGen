//! Retain a small number of examples. Partial stages in support chunks
//! must not exhaust the independent budget for damaged records.
use super::{Cancellation, Inventory, Path, Selection, fmt, inspect};
use inspect::{Absence, Issue, Problem};

fn clipped(text: &str) -> String {
    const CAP: usize = 360;
    let mut chars = text.chars().map(|c| if c.is_control() { '�' } else { c });
    let mut result: String = chars.by_ref().take(CAP).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

impl Inventory {
    pub(super) fn record(&mut self, finding: &Issue, limit: usize) {
        let list = if matches!(finding.problem, Problem::Partial(_)) {
            &mut self.partials
        } else {
            &mut self.issues
        };
        if list.len() >= limit {
            return;
        }
        let position = finding
            .pos
            .map_or_else(String::new, |p| format!("chunk ({}, {})", p.x, p.z));
        let name = finding
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        list.push(format!(
            "{}/{}  {}  {}",
            finding.store.directory(),
            clipped(&name),
            position,
            clipped(&finding.problem.to_string())
        ));
    }

    pub(super) fn sample_gaps(
        &mut self,
        root: &Path,
        area: &Selection,
        stop: &Cancellation,
        limit: usize,
    ) -> Result<(), inspect::Error> {
        for gap in inspect::missing(root, self.dimension, area, stop)? {
            let gap = match gap {
                Ok(gap) => gap,
                // Header failures already appear as unresolved positions
                // and are never inferred to be missing.
                Err(inspect::Error::Region(_) | inspect::Error::World(_))
                    if self.counts.unresolved != 0 =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            let why = match gap.reason {
                Absence::NoFile => "no region file",
                Absence::EmptySlots => "vacant slots",
            };
            let region = gap.mask.position();
            for (z, &row) in (region.z() * 32..).zip(gap.mask.rows()) {
                let mut bits = row;
                while bits != 0 {
                    let first = bits.trailing_zeros();
                    let last = first + (bits >> first).trailing_ones() - 1;
                    let x = region.x() * 32;
                    let lo = x + first.cast_signed();
                    let hi = x + last.cast_signed();
                    self.missing.push(format!(
                        "region/{}  chunk X {lo}..={hi}  Z {z}  {why}",
                        region.file_name()
                    ));
                    if self.missing.len() >= limit {
                        return Ok(());
                    }
                    bits &= !(u32::MAX >> (31 - last));
                }
            }
        }
        Ok(())
    }
}

impl fmt::Display for Inventory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let c = self.counts;
        writeln!(
            f,
            "{} region files    {} entity records    {} POI records",
            c.regions, c.entities, c.poi
        )?;
        if let (Some(requested), Some(missing)) = (c.requested, c.missing) {
            writeln!(f, "Requested {requested}    Missing {missing}")?;
        }
        writeln!(
            f,
            "Full {}    Partial {}    Unresolved {}",
            c.full, c.partial, c.unresolved
        )?;
        writeln!(
            f,
            "Corrupt {}    Unsupported {}    Orphaned {}",
            c.corrupt, c.unsupported, c.orphaned
        )?;
        for (title, items) in [
            ("Issues", &self.issues),
            ("Partial chunks", &self.partials),
            ("Missing ranges", &self.missing),
        ] {
            if !items.is_empty() {
                writeln!(f, "{title} (sample)")?;
                for line in items {
                    writeln!(f, "  {line}")?;
                }
            }
        }
        Ok(())
    }
}
