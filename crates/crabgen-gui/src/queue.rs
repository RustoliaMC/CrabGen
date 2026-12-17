//! Immutable snapshots of creation forms and a shared batch budget.

use crate::{theme, worker::Worker};
use crabgen_app::{
    action::Request,
    create::{self, batch},
};
use eframe::egui::{self, Ui};
use std::num::NonZeroUsize;

#[derive(Debug, Default)]
pub(super) struct Queue {
    pub(super) worlds: Vec<create::Request>,
    budget: batch::Budget,
}

impl Queue {
    pub(super) fn request(&self) -> Result<Request, String> {
        if self.worlds.is_empty() {
            return Err("Open Create and choose Add to batch first.".into());
        }
        Ok(Request::Batch(batch::Request {
            worlds: self.worlds.clone(),
            budget: self.budget,
        }))
    }

    pub(super) fn enqueue(&mut self, ui: &mut Ui, world: &create::Request) {
        let duplicate = self.worlds.iter().any(|x| x.world == world.world);
        if ui
            .add_enabled(!duplicate, egui::Button::new("Add to batch"))
            .clicked()
        {
            self.worlds.push(world.clone());
            ui.ctx().request_repaint();
        }
        if duplicate {
            theme::note(
                ui,
                "Destination already queued. Change the name to add another world.",
            );
        } else if !self.worlds.is_empty() {
            theme::note(
                ui,
                format!(
                    "{} queued · Open Batch to run them together.",
                    self.worlds.len()
                ),
            );
        }
    }

    pub(super) fn fields(&mut self, ui: &mut Ui) {
        theme::title(ui, "Shared resources");
        theme::note(
            ui,
            "Worlds share workers and a memory estimate. Each world keeps its own worker cap.",
        );
        egui::Grid::new("batch-budget")
            .num_columns(2)
            .show(ui, |ui| {
                for (label, value) in [
                    ("CPU workers", &mut self.budget.threads),
                    ("Parallel worlds", &mut self.budget.jobs),
                    ("Memory budget (MiB)", &mut self.budget.memory_mib),
                    ("Concurrent writers", &mut self.budget.writers),
                ] {
                    let mut raw = value.get();
                    ui.label(label);
                    if ui
                        .add(egui::DragValue::new(&mut raw).range(1..=usize::MAX))
                        .changed()
                    {
                        *value = NonZeroUsize::new(raw).unwrap_or(NonZeroUsize::MIN);
                    }
                    ui.end_row();
                }
            });
        ui.separator();
        theme::title(ui, "Queued worlds");
        theme::note(
            ui,
            "Only these snapshots will run. Change settings by removing a world and adding it again from Create.",
        );
        let mut remove = None;
        for (index, world) in self.worlds.iter().enumerate() {
            ui.push_id(index, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{}   {}", index + 1, world.name));
                    if ui.button("Remove").clicked() {
                        remove = Some(index);
                    }
                });
                ui.label(world.world.display().to_string());
                theme::note(
                    ui,
                    format!(
                        "Seed {}  ·  {}  ·  {} {} × {}  ·  {} workers",
                        world.seed,
                        world.preset,
                        world.area.shape(),
                        world.area.dimensions()[0],
                        world.area.dimensions()[1],
                        world.threads
                    ),
                );
                for (label, area) in [("Nether", world.nether), ("End", world.end)] {
                    if let Some(a) = area {
                        theme::note(
                            ui,
                            format!(
                                "{label}   {} {} × {} blocks at {}, {}",
                                a.shape(),
                                a.dimensions()[0],
                                a.dimensions()[1],
                                a.center()[0],
                                a.center()[1]
                            ),
                        );
                    }
                }
                ui.separator();
            });
        }
        if let Some(i) = remove {
            self.worlds.remove(i);
        }
        if !self.worlds.is_empty() && ui.button("Clear queue").clicked() {
            self.worlds.clear();
        }
    }

    pub(super) fn progress(&self, ui: &mut Ui, worker: &Worker) {
        theme::tag(ui, "PROGRESS");
        let states = worker.states();
        for (index, world) in self.worlds.iter().enumerate() {
            ui.push_id(index, |ui| {
                let state = states.get(index).copied().flatten();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{}   {}", index + 1, world.name));
                    if matches!(state, None | Some(batch::State::Running(_))) {
                        if worker.stopping_world(index) {
                            theme::note(ui, "Stopping…");
                        } else if ui.button("Cancel world").clicked() {
                            worker.cancel_world(index);
                        }
                    }
                });
                theme::note(ui, state.map_or_else(|| "Queued".into(), |s| s.to_string()));
                ui.separator();
            });
        }
    }
}
