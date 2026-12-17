//! Explicit consent stays bound to the preview currently on screen.
use crate::theme;
use crabgen_app::action::{
    Request,
    maintenance::{Change, Mode, Preview, Report, Request as Job, Token},
};
use crabgen_app::command::Shell;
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
            (Job::Pending(world), Report::ExpansionPending(path)) if path == world => {
                Some(Job::Recover(world.clone()))
            }
            (
                Job::Expand {
                    request,
                    confirm: None,
                },
                Report::ExpansionPreview(preview),
            ) if request == &preview.request => {
                let token = preview.token()?;
                (self.token.parse::<Token>() == Ok(token)).then(|| Job::Expand {
                    request: request.clone(),
                    confirm: Some(token),
                })
            }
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

    fn confirmation(&mut self, ui: &mut Ui, token: Token) {
        ui.separator();
        if ui.button("Copy approval token").clicked() {
            ui.ctx().copy_text(token.to_string());
        }
        ui.label("Paste the full token to approve every group");
        ui.add(
            TextEdit::singleline(&mut self.token)
                .char_limit(128)
                .desired_width(f32::INFINITY),
        );
        if !self.token.is_empty() && self.token.parse::<Token>() != Ok(token) {
            ui.colored_label(theme::CORAL, "The token must exactly match this preview.");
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
                self.confirmation(ui, preview.token());
                match change {
                    Change::Compact => "Apply compaction",
                    Change::Trim {
                        side: crabgen_app::save::maintenance::Side::Outside,
                        ..
                    } => "Delete outside selection",
                    Change::Trim {
                        side: crabgen_app::save::maintenance::Side::Inside,
                        ..
                    } => "Delete inside selection",
                }
            }
            (Job::Expand { confirm: None, .. }, Report::ExpansionPreview(preview)) => {
                self.confirmation(ui, preview.token()?);
                "Apply expansion"
            }
            (
                Job::Pending(_),
                Report::Pending { pending: true, .. } | Report::ExpansionPending(_),
            ) => "Recover interrupted work",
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
    use crabgen_anvil::RegionWriter;
    use crabgen_app::{
        action::{Cancellation, Report as ActionReport},
        profile::{Dimension, WorldSettings},
        save::{self, fresh},
    };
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
    fn expansion_consent_is_bound_to_the_exact_current_request() {
        use crabgen_app::{
            action::{
                maintenance::{Expansion, ExpansionPreview},
                selection::{Adjustment, Anchor},
            },
            expand,
            selection::{Selection, Shape, Size},
        };
        let area = Selection::centered(Shape::Circle, [-8, 8], Size::Side(16)).unwrap();
        let request = Expansion {
            world: "base".into(),
            data: "a cache".into(),
            dimension: Dimension::Nether,
            anchor: Anchor::Area(area),
            adjustment: Adjustment::None,
            threads: NonZeroUsize::MIN,
        };
        let job = Job::Expand {
            request: request.clone(),
            confirm: None,
        };
        let mut result = Report::ExpansionPreview(Box::new(ExpansionPreview {
            area,
            request,
            plan: expand::Preview {
                token: [12; 32],
                settings: WorldSettings::normal(0),
                dimension: Dimension::Nether,
                targets: expand::Counts {
                    missing: 1,
                    ..expand::Counts::default()
                },
                support: expand::Counts::default(),
            },
        }));
        let mut state = Review {
            token: "0c".repeat(32),
            ..Review::default()
        };
        assert!(state.authorized(&job, &result).is_none());
        state.reviewed = true;
        assert!(matches!(
            state.authorized(&job, &result),
            Some(Job::Expand {
                confirm: Some(_),
                ..
            })
        ));
        state.token.push('a');
        assert!(state.authorized(&job, &result).is_none());
        state.token.pop();
        let mut edited = job.clone();
        if let Job::Expand { request, .. } = &mut edited {
            request.data = "different cache".into();
        }
        assert!(state.authorized(&edited, &result).is_none());
        if let Report::ExpansionPreview(view) = &mut result {
            view.plan.targets = expand::Counts {
                full: 1,
                ..expand::Counts::default()
            };
        }
        assert!(state.authorized(&job, &result).is_none());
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
