//! Native desktop for `CrabGen`.

#![cfg(feature = "gui")]

mod form;
mod inputs;
mod inspection;
mod maintenance;
mod planning;
mod queue;
mod settings;
#[cfg(test)]
mod tests;
mod theme;
mod worker;

use crabgen_app::action::{Progress, Report, Request};
use crabgen_app::command::Shell;
use eframe::egui::{self, Button, RichText, Ui};
use form::{Form, Mode};
use std::time::{Duration, Instant};
use theme::{BASE, CORAL, MINT, MUTED, TEXT};
use worker::{Outcome, Worker};

/// Result returned by the native desktop event loop.
pub use eframe::Result;

/// Open the desktop window and run its event loop on the main thread.
///
/// # Errors
///
/// Returns the native backend error if the window, renderer or event loop fails.
pub fn run() -> Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1030.0, 740.0])
            .with_min_inner_size([640.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "CrabGen",
        options,
        Box::new(|cc| {
            theme::configure(&cc.egui_ctx);
            Ok(Box::new(Desktop::default()))
        }),
    )
}

#[derive(Default)]
struct Desktop {
    form: Form,
    worker: Option<Worker>,
    result: Option<Outcome>,
    last: Option<Request>,
    copied: Option<Instant>,
}

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl Desktop {
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(work) = &mut self.worker {
            if let Some(outcome) = work.poll() {
                self.result = Some(outcome);
                self.worker = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }
        if let Some(time) = self.copied {
            let left = Duration::from_secs(2).saturating_sub(time.elapsed());
            if left.is_zero() {
                self.copied = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BASE).inner_margin(24))
            .show(ui, |ui| {
                theme::header(ui);
                ui.add_space(6.0);
                ui.add_enabled_ui(self.worker.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for mode in Mode::ALL {
                            let active = self.form.mode == mode;
                            let text = RichText::new(mode.title())
                                .color(if active { MINT } else { MUTED })
                                .strong();
                            let button = Button::new(text)
                                .selected(active)
                                .frame_when_inactive(active)
                                .corner_radius(6);
                            if ui.add_sized([98.0, 36.0], button).clicked() {
                                self.form.mode = mode;
                                self.form.maintenance.review.reset();
                                self.copied = None;
                                self.result = None;
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                });
                ui.separator();
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt(self.form.mode.title())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if ui.available_width() >= 880.0 {
                            ui.columns(2, |cols| {
                                self.editor(&mut cols[0]);
                                self.details(&mut cols[1]);
                            });
                        } else {
                            self.editor(ui);
                            self.details(ui);
                        }
                    });
            });
    }

    fn editor(&mut self, ui: &mut Ui) {
        theme::card(ui, |ui| {
            ui.add_enabled_ui(self.worker.is_none(), |ui| {
                inputs::fields(ui, &mut self.form);
            });
            let request = self.form.request();
            if self.last.as_ref() != request.as_ref().ok() {
                self.result = None;
                self.copied = None;
                self.form.maintenance.review.reset();
                self.last = request.as_ref().ok().cloned();
            }
            if let Err(message) = &request {
                ui.colored_label(CORAL, message);
            }
            ui.add_space(4.0);
            let size = [ui.available_width(), 40.0];
            if let Some(worker) = &self.worker {
                if worker.stopping() {
                    theme::note(ui, "Stopping after current work finishes…");
                } else if ui
                    .add_sized(size, Button::new(RichText::new("Cancel").color(CORAL)))
                    .clicked()
                {
                    worker.cancel();
                }
            } else {
                if let Ok(Request::Create(world)) = &request {
                    self.form.queue.enqueue(ui, world);
                }
                let label = if self.form.mode == Mode::Maintain && self.form.maintenance.expanding()
                {
                    "Preview expansion"
                } else {
                    self.form.mode.submit()
                };
                ui.add_enabled_ui(request.is_ok(), |ui| {
                    if ui.add_sized(size, theme::primary(label)).clicked()
                        && let Ok(request) = request
                    {
                        self.launch(ui, request);
                    }
                });
            }
        });
    }

    fn launch(&mut self, ui: &Ui, request: Request) {
        self.result = None;
        self.form.maintenance.review.reset();
        match Worker::launch(request) {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => self.result = Some(Outcome::Failed(error.to_string())),
        }
        ui.ctx().request_repaint();
    }

    fn coverage(&self, ui: &mut Ui) {
        if self.form.mode == Mode::Plan && self.form.planning.active() {
            planning::coverage(ui, &self.form);
            return;
        }
        if self.form.mode.has_square()
            && let Ok(chunks) = self.form.preview()
        {
            if chunks.z().end().abs_diff(*chunks.z().start()) > 4096
                && matches!(self.form.mode, Mode::Create | Mode::Verify)
            {
                theme::note(ui, "Use Plan for counts over 4,096 chunk rows.");
                return;
            }
            theme::card(ui, |ui| {
                theme::tag(ui, "COVERAGE");
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(grouped(chunks.chunk_count()))
                            .size(34.0)
                            .strong()
                            .color(TEXT),
                    );
                    theme::note(
                        ui,
                        if self.form.mode == Mode::Create {
                            "Overworld chunks"
                        } else {
                            "chunks per world"
                        },
                    );
                });
                ui.separator();
                ui.columns(2, |cols| {
                    for (col, (label, range)) in cols
                        .iter_mut()
                        .zip([("Chunk X", chunks.x()), ("Chunk Z", chunks.z())])
                    {
                        theme::note(col, label);
                        col.monospace(format!("{}  to  {}", range.start(), range.end()));
                    }
                });
                if self.form.mode == Mode::Create {
                    let creation = &self.form.creation;
                    let mut total = chunks.chunk_count();
                    for (label, extra) in [("Nether", &creation.nether), ("End", &creation.end)] {
                        if let Ok(Some(plan)) = extra.selected()
                            && plan.z().end().abs_diff(*plan.z().start()) <= 4096
                        {
                            total += plan.chunk_count();
                            ui.separator();
                            ui.label(format!("{label}    {} chunks", grouped(plan.chunk_count())));
                            ui.monospace(format!("X {:?}    Z {:?}", plan.x(), plan.z()));
                        }
                    }
                    if total > chunks.chunk_count() {
                        theme::note(ui, format!("{} total target chunks", grouped(total)));
                    }
                }
            });
        }
    }

    fn command(&mut self, ui: &mut Ui) {
        if let Some(request) = &self.last {
            theme::card(ui, |ui| {
                let shell = Shell::local();
                theme::tag(ui, "CLI COMMAND");
                let mut page;
                let shown = if matches!(request, Request::Maintenance(_)) {
                    page = request.clone();
                    if let Request::Maintenance(crabgen_app::action::maintenance::Request::Edit {
                        mode: crabgen_app::action::maintenance::Mode::Preview(ref mut number),
                        ..
                    }) = page
                    {
                        *number = self.form.maintenance.review.page_number();
                    }
                    &page
                } else {
                    request
                };
                match shell.render(shown) {
                    Ok(command) => {
                        egui::Frame::new()
                            .fill(BASE)
                            .inner_margin(12)
                            .corner_radius(6)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&command).monospace().color(TEXT),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                        ui.horizontal(|ui| {
                            let label = if self.copied.is_some() {
                                "Copied"
                            } else {
                                "Copy command"
                            };
                            if ui.button(label).clicked() {
                                ui.ctx().copy_text(command);
                                self.copied = Some(Instant::now());
                                ui.ctx().request_repaint();
                            }
                            theme::note(ui, shell.name());
                        });
                    }
                    Err(message) => {
                        ui.colored_label(CORAL, message);
                    }
                }
            });
        }
    }

    fn details(&mut self, ui: &mut Ui) {
        self.coverage(ui);
        if let Some(worker) = &self.worker {
            theme::card(ui, |ui| {
                if self.form.mode == Mode::Batch {
                    self.form.queue.progress(ui, worker);
                } else {
                    status(ui, worker);
                }
            });
        }
        let mut confirmed = None;
        if let Some(result) = &self.result {
            theme::card(ui, |ui| {
                theme::tag(ui, "RESULT");
                match result {
                    Outcome::Cancelled => theme::note(ui, "Operation cancelled."),
                    Outcome::Failed(message) => {
                        ui.colored_label(CORAL, message);
                    }
                    Outcome::Finished(Report::Maintenance(report)) => {
                        confirmed =
                            self.form
                                .maintenance
                                .review
                                .show(ui, self.last.as_ref(), report);
                    }
                    Outcome::Finished(report) => {
                        ui.add(
                            egui::Label::new(RichText::new(report.to_string()).monospace())
                                .wrap()
                                .selectable(true),
                        );
                        verify_action(ui, &mut self.form, report);
                    }
                }
            });
        }
        if let Some(request) = confirmed {
            self.launch(ui, request);
        }
        self.command(ui);
        if !self.form.mode.has_square()
            && !matches!(self.form.mode, Mode::Batch | Mode::Maintain)
            && self.result.is_none()
            && self.worker.is_none()
        {
            theme::note(ui, "Read-only operation. No world files will be changed.");
        }
    }
}

fn verify_action(ui: &mut Ui, form: &mut Form, report: &Report) {
    let settings = match report {
        Report::Batch(batch) => {
            let mut chosen = None;
            for (i, job) in batch.outcomes.iter().enumerate() {
                if let Ok(created) = &job.result {
                    ui.push_id(i, |ui| {
                        if ui
                            .button(format!("Verify world {} · Overworld", i + 1))
                            .clicked()
                        {
                            chosen = Some(created);
                        }
                    });
                }
            }
            let Some(created) = chosen else {
                return;
            };
            let Some(path) = created.world.to_str() else {
                return;
            };
            path.clone_into(&mut form.world);
            form.show_area(created.area);
            form.verify_dimension = crabgen_app::profile::Dimension::Overworld;
            created.settings
        }
        Report::Created(created) => {
            let Some(path) = created.world.to_str() else {
                return;
            };
            let mut selected = None;
            ui.horizontal_wrapped(|ui| {
                let label = if created.additional.is_empty() {
                    "Verify this world"
                } else {
                    "Verify Overworld"
                };
                if ui.button(label).clicked() {
                    selected = Some(crabgen_app::profile::Dimension::Overworld);
                    form.show_area(created.area);
                }
                for report in &created.additional {
                    if ui
                        .button(format!("Verify {}", report.dimension.label()))
                        .clicked()
                    {
                        selected = Some(report.dimension);
                        form.show_area(report.area);
                    }
                }
            });
            let Some(dimension) = selected else {
                return;
            };
            path.clone_into(&mut form.world);
            form.verify_dimension = dimension;
            created.settings
        }
        Report::Inspection(summary) if ui.button("Use settings in Verify").clicked() => {
            inspection::verify(form, summary);
            summary.world.settings
        }
        Report::Inspect(settings) if ui.button("Use settings in Verify").clicked() => *settings,
        _ => return,
    };
    form.expected_seed = settings.seed.to_string();
    form.expected_preset = settings.preset;
    form.expected_structures = settings.structures;
    form.mode = Mode::Verify;
    ui.ctx().request_repaint();
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn status(ui: &mut Ui, worker: &Worker) {
    theme::tag(ui, "PROGRESS");
    let (completed, total) = match worker.latest() {
        Some(Progress::Batch(index, state)) => {
            ui.label(format!("World {}    {state}", index + 1));
            return;
        }
        Some(Progress::Create(stage)) => {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(stage.to_string());
            });
            return;
        }
        Some(Progress::Benchmark(p)) => {
            ui.label(format!(
                "{:.2} chunks/s   ·   {:.1} s",
                p.rate(),
                p.elapsed.as_secs_f64()
            ));
            (p.completed, p.total)
        }
        Some(Progress::Maintenance(stage)) => {
            maintenance::progress(ui, stage);
            return;
        }
        Some(Progress::Inspection {
            dimension,
            regions,
            full,
            partial,
        }) => {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(format!("Inspecting {dimension}"));
            });
            theme::note(
                ui,
                format!("{regions} files · {full} full · {partial} partial"),
            );
            return;
        }
        Some(Progress::Verify { terrain, total }) => (terrain, total),
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                theme::note(ui, "Preparing inputs…");
            });
            return;
        }
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "Fraction used only for drawing progress, exact counts are shown separately"
    )]
    let fraction = completed as f32 / total as f32;
    ui.add(egui::ProgressBar::new(fraction).fill(MINT));
    theme::note(
        ui,
        format!(
            "{} of {} terrain chunks",
            grouped(completed),
            grouped(total)
        ),
    );
}
