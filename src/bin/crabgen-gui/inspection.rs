//! Build read-only record requests. All filesystem work runs on the worker.
use crate::{
    inputs,
    planning::{self, Planning},
    theme,
};
use crabgen::{
    action::{
        Request,
        inspection::{self, Scope},
    },
    profile::Dimension,
};
use eframe::egui::{DragValue, TextEdit, Ui};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Metadata,
    Inventory,
    Region,
    Selection,
}

#[derive(Debug)]
pub(super) struct Inspection {
    target: Target,
    all: bool,
    dimension: Dimension,
    coordinates: [String; 2],
    shape: Planning,
    limit: u8,
}

impl Default for Inspection {
    fn default() -> Self {
        Self {
            target: Target::Metadata,
            all: true,
            dimension: Dimension::Overworld,
            coordinates: ["0".into(), "0".into()],
            shape: Planning::stopped(),
            limit: inspection::DEFAULT_LIMIT,
        }
    }
}

impl Inspection {
    pub(super) fn fields(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (target, label) in [
                (Target::Metadata, "Metadata"),
                (Target::Inventory, "Inventory"),
                (Target::Region, "Region"),
                (Target::Selection, "Selection"),
            ] {
                ui.selectable_value(&mut self.target, target, label);
            }
        });
        if self.target == Target::Metadata {
            theme::note(ui, "Read the version, seed, preset and structure setting.");
            return;
        }
        if self.target == Target::Inventory {
            ui.checkbox(&mut self.all, "All dimensions");
            theme::note(
                ui,
                "Check all saved terrain, entity and POI records. Large worlds can take time.",
            );
        }
        if self.target != Target::Inventory || !self.all {
            inputs::dimension(ui, &mut self.dimension);
        }
        if self.target == Target::Region {
            ui.columns(2, |columns| {
                for (col, (label, value)) in columns.iter_mut().zip(
                    ["Region X", "Region Z"]
                        .into_iter()
                        .zip(&mut self.coordinates),
                ) {
                    col.label(label);
                    col.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
                }
            });
            theme::note(
                ui,
                "Use the X and Z in r.X.Z.mca. One region contains 32 × 32 chunks.",
            );
        }
        if self.target == Target::Selection {
            planning::shape_fields(ui, &mut self.shape);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Examples per group");
            ui.add(DragValue::new(&mut self.limit).range(0..=inspection::MAX_LIMIT));
            theme::note(ui, "0 for totals only");
        });
    }

    pub(super) fn request(&self, world: PathBuf) -> Result<Request, String> {
        let dimension = self.dimension;
        let scope = match self.target {
            Target::Metadata => return Ok(Request::Inspect(world)),
            Target::Inventory => Scope::Inventory((!self.all).then_some(dimension)),
            Target::Region => {
                let [x, z] = self.coordinates.each_ref().map(|v| {
                    v.trim()
                        .parse()
                        .map_err(|_| "Enter whole region X and Z coordinates.")
                });
                let position = [x?, z?];
                inspection::region(position).map_err(|e| e.to_string())?;
                Scope::Region {
                    dimension,
                    position,
                }
            }
            Target::Selection => {
                let (anchor, adjustment) = self.shape.resolve()?;
                Scope::Scan {
                    dimension,
                    anchor,
                    adjustment,
                }
            }
        };
        Ok(Request::Inspection(inspection::Request {
            world,
            scope,
            limit: self.limit,
        }))
    }
}

pub(super) fn arguments(job: &inspection::Request, args: &mut Vec<String>) {
    args.push("inspect".into());
    match &job.scope {
        Scope::Inventory(_) => args.push("--inventory".into()),
        Scope::Region { position, .. } => {
            args.extend(["--scan".into(), "--region".into()]);
            args.extend(position.map(|n| n.to_string()));
        }
        Scope::Scan {
            anchor, adjustment, ..
        } => {
            args.push("--scan".into());
            planning::anchor_args(args, anchor, *adjustment);
        }
    }
    if let Some(dimension) = job.scope.dimension() {
        args.extend(["--dimension".into(), dimension.to_string()]);
    }
    args.extend(["--limit".into(), job.limit.to_string()]);
}

pub(super) fn verify(form: &mut crate::form::Form, summary: &inspection::Report) {
    if let [result] = summary.results.as_slice() {
        form.verify_dimension = result.dimension;
    }
    if let Some(area) = summary.area
        && area.shape() == crabgen::selection::Shape::Square
    {
        form.side = area.dimensions()[0].to_string();
        [form.x, form.z] = area.center().map(|n| n.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn replay_all_inspection_targets_without_reading_world() {
        let mut form = Inspection {
            coordinates: ["-1".into(), "2".into()],
            limit: 0,
            ..Inspection::default()
        };
        for target in [
            Target::Metadata,
            Target::Inventory,
            Target::Region,
            Target::Selection,
        ] {
            form.target = target;
            for all in [true, false] {
                form.all = all;
                for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                    form.dimension = dim;
                    let request = form.request("-my world".into()).unwrap();
                    let args = crate::command::arguments(&request).unwrap();
                    let parsed = crate::cli::Cli::try_parse_from(&args)
                        .unwrap()
                        .request()
                        .unwrap();
                    assert_eq!(parsed, Some(request), "{args:?}");
                }
            }
        }
    }
}
