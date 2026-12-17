//! Explicit consent stays bound to the preview currently on screen.
use crate::{command::Shell, theme};
use crabgen::action::{
    Request,
    maintenance::{Change, Mode, Preview, Report, Request as Job, Token},
};
use eframe::egui::{self, DragValue, TextEdit, Ui};
use std::num::NonZeroUsize;

#[derive(Default, Debug)]
pub(crate) struct Review {
    page: usize,
    reviewed: bool,
    token: String,
}

impl Review {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn page_number(&self) -> NonZeroUsize {
        NonZeroUsize::new(self.page).unwrap_or(NonZeroUsize::MIN)
    }

    fn page(&mut self, ui: &mut Ui, preview: &Preview) -> Preview {
        let mut view = preview.clone();
        let total = view.plan.groups().len();
        if total > 1 {
            self.page = self.page.clamp(1, total);
            ui.horizontal_wrapped(|ui| {
                ui.label("Group");
                ui.add(DragValue::new(&mut self.page).range(1..=total));
                ui.label(format!("of {total}"));
                if ui
                    .add_enabled(self.page > 1, egui::Button::new("Previous"))
                    .clicked()
                {
                    self.page -= 1;
                }
                if ui
                    .add_enabled(self.page < total, egui::Button::new("Next"))
                    .clicked()
                {
                    self.page += 1;
                }
            });
            view.page = self.page_number();
        }
        view
    }

    fn authorized(&self, job: &Job, report: &Report) -> Option<Job> {
        if !self.reviewed {
            return None;
        }
        match (job, report) {
            (
                Job::Pending(world),
                Report::Pending {
                    world: path,
                    pending: true,
                },
            ) if path == world => Some(Job::Recover(world.clone())),
            (
                Job::Edit {
                    world,
                    dimension,
                    change,
                    mode: Mode::Preview(_),
                },
                Report::Preview(preview),
            ) if *world == preview.world
                && *dimension == preview.dimension
                && *change == preview.change
                && !preview.plan.groups().is_empty()
                && self.token.parse::<Token>() == Ok(preview.token()) =>
            {
                Some(Job::Edit {
                    world: world.clone(),
                    dimension: *dimension,
                    change: *change,
                    mode: Mode::Apply(preview.token()),
                })
            }
            _ => None,
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        current: Option<&Request>,
        report: &Report,
    ) -> Option<Request> {
        let text = if let Report::Preview(preview) = report {
            self.page(ui, preview).to_string()
        } else {
            report.to_string()
        };
        ui.add(
            egui::Label::new(egui::RichText::new(text).monospace())
                .wrap()
                .selectable(true),
        );
        let Some(Request::Maintenance(job)) = current else {
            return None;
        };
        let button = match (job, report) {
            (Job::Edit { change, .. }, Report::Preview(preview))
                if !preview.plan.groups().is_empty() =>
            {
                ui.separator();
                if ui.button("Copy approval token").clicked() {
                    ui.ctx().copy_text(preview.token().to_string());
                }
                ui.label("Paste the full token to approve every group");
                ui.add(
                    TextEdit::singleline(&mut self.token)
                        .char_limit(128)
                        .desired_width(f32::INFINITY),
                );
                if !self.token.is_empty() && self.token.parse::<Token>() != Ok(preview.token()) {
                    ui.colored_label(theme::CORAL, "The token must exactly match this preview.");
                }
                match change {
                    Change::Compact => "Apply compaction",
                    Change::Trim {
                        side: crabgen::save::maintenance::Side::Outside,
                        ..
                    } => "Delete outside selection",
                    Change::Trim {
                        side: crabgen::save::maintenance::Side::Inside,
                        ..
                    } => "Delete inside selection",
                }
            }
            (Job::Pending(_), Report::Pending { pending: true, .. }) => "Recover interrupted work",
            _ => return None,
        };
        ui.checkbox(
            &mut self.reviewed,
            "I reviewed the full scope and understand this changes the stopped world.",
        );
        let confirmed = self.authorized(job, report).map(Request::Maintenance);
        let run = ui
            .add_enabled(
                confirmed.is_some(),
                egui::Button::new(egui::RichText::new(button).color(theme::CORAL)),
            )
            .clicked();
        if let Some(request) = &confirmed {
            match Shell::local().render(request) {
                Ok(command) => {
                    theme::note(ui, "The confirmed command can modify this save.");
                    if ui.button("Copy confirmed command").clicked() {
                        ui.ctx().copy_text(command);
                    }
                }
                Err(message) => {
                    ui.colored_label(theme::CORAL, message);
                }
            }
        }
        run.then_some(confirmed).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen::{
        action::{Cancellation, Report as ActionReport},
        profile::{Dimension, WorldSettings},
        save::{self, fresh},
    };
    use crabgen_anvil::RegionWriter;
    use crabgen_nbt::{Limits, encode_gzip};
    use std::fs;

    #[test]
    fn approval_requires_the_current_plan_and_explicit_review() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let docs = fresh::metadata(WorldSettings::normal(0), "Review", [0, 64, 0]).unwrap();
        for (name, doc) in [
            (save::LEVEL, docs.level),
            (save::GENERATION, docs.generation),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, encode_gzip(&doc, Limits::default()).unwrap()).unwrap();
        }
        let region = root.join(save::OVERWORLD).join("region");
        fs::create_dir_all(&region).unwrap();
        RegionWriter::create(region.join("r.0.0.mca"))
            .unwrap()
            .finish()
            .unwrap();
        let job = Job::Edit {
            world: root.into(),
            dimension: Dimension::Overworld,
            change: Change::Compact,
            mode: Mode::Preview(NonZeroUsize::MIN),
        };
        let ActionReport::Maintenance(report) = Request::Maintenance(job.clone())
            .run(&Cancellation::default(), |_| {})
            .unwrap()
        else {
            panic!("expected maintenance")
        };
        let Report::Preview(preview) = report.as_ref() else {
            panic!("expected preview")
        };
        let mut review = Review {
            token: preview.token().to_string(),
            ..Review::default()
        };
        assert!(review.authorized(&job, &report).is_none());
        review.reviewed = true;
        assert!(
            matches!(review.authorized(&job,&report),Some(Job::Edit{mode:Mode::Apply(t),..})if t==preview.token())
        );
        review.token.push('1');
        assert!(review.authorized(&job, &report).is_none());
        review.reset();
        assert!(review.authorized(&job, &report).is_none());
        assert!(!root.join("session.lock").exists());
    }

    #[test]
    fn recovery_requires_the_same_world_and_explicit_review() {
        let pending = Job::Pending("one".into());
        let report = Report::Pending {
            world: "one".into(),
            pending: true,
        };
        let mut review = Review::default();
        assert!(review.authorized(&pending, &report).is_none());
        review.reviewed = true;
        assert_eq!(
            review.authorized(&pending, &report),
            Some(Job::Recover("one".into()))
        );
        assert!(
            review
                .authorized(&Job::Pending("two".into()), &report)
                .is_none()
        );
        assert!(
            review
                .authorized(
                    &pending,
                    &Report::Pending {
                        world: "one".into(),
                        pending: false
                    }
                )
                .is_none()
        );
    }
}
