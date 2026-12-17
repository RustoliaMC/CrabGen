//! Preview controls remain separate from approval of a completed report.
mod review;
#[cfg(test)]
mod tests;

use crate::{
    form::Form,
    inputs,
    planning::{self, Planning},
    theme,
};
use crabgen_app::{
    action::{
        Request,
        maintenance::{self, Change, Mode},
    },
    profile::Dimension,
    save::maintenance::Side,
};
use eframe::egui::{TextEdit, Ui};
use std::num::NonZeroUsize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Expand,
    Compact,
    Trim,
    Recover,
}

#[derive(Debug)]
pub(super) struct Maintenance {
    kind: Kind,
    dimension: Dimension,
    shape: Planning,
    side: Side,
    filtered: bool,
    ticks: String,
    pub(super) review: review::Review,
}

impl Default for Maintenance {
    fn default() -> Self {
        Self {
            kind: Kind::Compact,
            dimension: Dimension::Overworld,
            shape: Planning::stopped(),
            side: Side::Outside,
            filtered: true,
            ticks: "0".into(),
            review: review::Review::default(),
        }
    }
}

impl Maintenance {
    pub(super) fn expanding(&self) -> bool {
        self.kind == Kind::Expand
    }

    pub(super) fn fields(&mut self, ui: &mut Ui, world: &mut String) {
        theme::title(ui, "Stopped world");
        inputs::folder(ui, "Folder containing level.dat", world);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.kind, Kind::Expand, "Expand");
            ui.selectable_value(&mut self.kind, Kind::Compact, "Compact");
            ui.selectable_value(&mut self.kind, Kind::Trim, "Trim");
            ui.selectable_value(&mut self.kind, Kind::Recover, "Recover");
        });
        theme::note(
            ui,
            "Preview is read-only. Stop Minecraft and all editors. Make an independent backup before confirming any changes.",
        );
        if self.kind == Kind::Recover {
            theme::note(
                ui,
                "Check for interrupted work. Recovery finishes the active transaction and retires the request without resuming remaining groups.",
            );
            return;
        }
        inputs::dimension(ui, &mut self.dimension);
        if self.kind == Kind::Compact {
            theme::note(
                ui,
                "Repack all existing files in the chosen dimension. Keep all saved chunks.",
            );
            return;
        }
        if self.expanding() {
            theme::title(ui, "Expand the selected area");
            theme::note(
                ui,
                "Uses the world's saved settings and keeps existing full chunks. The preview includes support chunks. Terrain and structures may have seams.",
            );
            planning::shape_fields(ui, &mut self.shape);
            return;
        }
        theme::title(ui, "Remove full chunks");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.side, Side::Outside, "Outside selection");
            ui.selectable_value(&mut self.side, Side::Inside, "Inside selection");
        });
        planning::shape_fields(ui, &mut self.shape);
        ui.checkbox(&mut self.filtered, "Limit inhabited time");
        if self.filtered {
            ui.label("Maximum ticks, inclusive");
            ui.add(TextEdit::singleline(&mut self.ticks).desired_width(f32::INFINITY));
            theme::note(
                ui,
                "Unknown times are preserved. Even a zero-tick chunk can contain player changes.",
            );
        }
        if !self.filtered {
            theme::note(
                ui,
                "No time limit. Full chunks with unknown or high inhabited time are eligible.",
            );
        }
        ui.colored_label(
            theme::CORAL,
            "A confirmed trim deletes matching chunks, entities and points of interest.",
        );
    }

    pub(super) fn request(&self, form: &Form) -> Result<Request, String> {
        let world = form.world_path()?;
        let change = match self.kind {
            Kind::Expand => {
                let (anchor, adjustment) = self.shape.resolve()?;
                let (data, threads) = form.resources()?;
                let request = maintenance::Expansion {
                    world,
                    data,
                    dimension: self.dimension,
                    threads,
                    anchor,
                    adjustment,
                };
                return Ok(Request::Maintenance(maintenance::Request::Expand {
                    request,
                    confirm: None,
                }));
            }
            Kind::Compact => Change::Compact,
            Kind::Recover => return Ok(Request::Maintenance(maintenance::Request::Pending(world))),
            Kind::Trim => {
                let (anchor, adjustment) = self.shape.resolve()?;
                let max_inhabited_time = if self.filtered {
                    Some(
                        self.ticks
                            .trim()
                            .parse()
                            .map_err(|_| "Enter a nonnegative whole tick count.")?,
                    )
                } else {
                    None
                };
                Change::Trim {
                    anchor,
                    adjustment,
                    side: self.side,
                    max_inhabited_time,
                }
            }
        };
        Ok(Request::Maintenance(maintenance::Request::Edit {
            world,
            dimension: self.dimension,
            change,
            mode: Mode::Preview(NonZeroUsize::MIN),
        }))
    }
}

pub(super) fn progress(ui: &mut Ui, stage: maintenance::Stage) {
    let status = stage.to_string();
    let Some((done, total)) = stage.counts() else {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(status);
        });
        return;
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "Only the progress bar rounds. Exact counts appear in the label."
    )]
    let fraction = done as f32 / total.max(1) as f32;
    ui.add(eframe::egui::ProgressBar::new(fraction).fill(theme::MINT));
    theme::note(ui, status);
}
