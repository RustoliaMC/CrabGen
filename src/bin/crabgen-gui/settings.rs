//! Edit the same typed world settings accepted by the CLI.
use crate::theme::{self, CORAL};
use crabgen::{
    create::Spawn,
    save::fresh::{Difficulty, GameMode, Options, RuleValue, WorldBorder},
};
use eframe::egui::{self, ComboBox, DragValue, TextEdit, Ui};

#[derive(Debug, Default)]
pub(super) struct Setup {
    options: Options,
    border: Option<Border>,
    exact: Option<[i32; 3]>,
    filter: String,
}

#[derive(Debug)]
struct Border {
    center: [f64; 2],
    size: f64,
    damage: f64,
    safe: f64,
    blocks: i32,
    ticks: i32,
}

impl Default for Border {
    fn default() -> Self {
        let border = WorldBorder::default();
        Self {
            center: border.center(),
            size: border.size(),
            damage: border.damage_per_block(),
            safe: border.safe_zone(),
            blocks: border.warning_blocks(),
            ticks: border.warning_time(),
        }
    }
}

impl Border {
    fn edit(&mut self, ui: &mut Ui) {
        for (label, value) in [
            ("Diameter", &mut self.size),
            ("Damage per block", &mut self.damage),
            ("Safe distance", &mut self.safe),
        ] {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.add(DragValue::new(value).speed(0.1).max_decimals(8));
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (axis, value) in ["X", "Z"].into_iter().zip(&mut self.center) {
                ui.label(format!("Center {axis}"));
                ui.add(DragValue::new(value).max_decimals(8));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Warn within");
            ui.add(DragValue::new(&mut self.blocks).suffix(" blocks"));
            ui.add(DragValue::new(&mut self.ticks).suffix(" ticks"));
        });
        theme::note(
            ui,
            "The same border applies in each dimension’s own coordinates.",
        );
    }
}

impl Setup {
    pub(super) fn options(&self) -> Result<Box<Options>, String> {
        let mut options = self.options.clone();
        if let Some(b) = &self.border {
            options.border = Some(
                WorldBorder::new(b.center, b.size)
                    .and_then(|border| border.with_damage(b.damage, b.safe))
                    .and_then(|border| border.with_warning(b.blocks, b.ticks))
                    .map_err(|e| e.to_string())?,
            );
        }
        Ok(Box::new(options))
    }

    pub(super) fn spawn(&self, at_center: bool) -> Spawn {
        if let Some(block) = self.exact {
            Spawn::Exact(block)
        } else if at_center {
            Spawn::Center
        } else {
            Spawn::Default
        }
    }

    pub(super) fn edit(&mut self, ui: &mut Ui, at_center: &mut bool) {
        ui.add_enabled_ui(self.exact.is_none(), |ui| {
            ui.checkbox(at_center, "Start spawn search in the center chunk");
        });
        if self.exact.is_none() && !*at_center {
            theme::note(ui, "Default spawn must fit in the selected area.");
        }
        ui.collapsing("World settings", |ui| {
            if ui
                .checkbox(&mut self.options.hardcore, "Hardcore")
                .changed()
                && self.options.hardcore
            {
                self.options.mode = GameMode::Survival;
                self.options.difficulty = Difficulty::Hard;
                self.options.cheats = false;
                self.options.bonus_chest = false;
            }
            ui.add_enabled_ui(!self.options.hardcore, |ui| {
                ui.columns(2, |cols| {
                    choice(
                        &mut cols[0],
                        "Game mode",
                        &mut self.options.mode,
                        GameMode::ALL,
                    );
                    choice(
                        &mut cols[1],
                        "Difficulty",
                        &mut self.options.difficulty,
                        Difficulty::ALL,
                    );
                });
                ui.checkbox(&mut self.options.cheats, "Allow cheats");
                ui.checkbox(&mut self.options.bonus_chest, "Bonus chest");
            });
            let mut exact = self.exact.is_some();
            if ui.checkbox(&mut exact, "Set exact spawn").changed() {
                *at_center = false;
                self.exact = exact.then_some([0, 64, 0]);
            }
            if let Some(block) = &mut self.exact {
                ui.horizontal_wrapped(|ui| {
                    for (axis, value) in ["X", "Y", "Z"].into_iter().zip(block) {
                        ui.label(axis);
                        ui.add(DragValue::new(value));
                    }
                });
                ui.colored_label(
                    CORAL,
                    "Exact coordinates bypass the surface search. Check that the spawn is safe.",
                );
            }
            let mut fixed = self.border.is_some();
            if ui.checkbox(&mut fixed, "Set world border").changed() {
                self.border = fixed.then(Border::default);
            }
            if let Some(border) = &mut self.border {
                border.edit(ui);
            }
            ui.collapsing(
                format!(
                    "Game rules · {} changed",
                    self.options.rules.overrides().len()
                ),
                |ui| self.rules(ui),
            );
        });
    }

    fn rules(&mut self, ui: &mut Ui) {
        ui.add(TextEdit::singleline(&mut self.filter).hint_text("Filter by rule name"));
        if ui.button("Reset rules").clicked() {
            self.options.rules = crabgen::save::fresh::GameRules::default();
        }
        let rules = self.options.rules.clone();
        let filter = self.filter.trim().to_ascii_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("game rules")
            .max_height(270.0)
            .show(ui, |ui| {
                for (name, mut value) in rules.iter().filter(|(k, _)| k.contains(&filter)) {
                    ui.push_id(name, |ui| {
                        let changed = match &mut value {
                            RuleValue::Bool(flag) => ui.checkbox(flag, name).changed(),
                            RuleValue::Int(number) => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(name);
                                    ui.add(DragValue::new(number)).changed()
                                })
                                .inner
                            }
                        };
                        if changed && let Err(error) = self.options.rules.set_value(name, value) {
                            ui.colored_label(CORAL, error.to_string());
                        }
                    });
                }
            });
    }
}

fn choice<T: Copy + Eq + std::fmt::Display>(
    ui: &mut Ui,
    label: &str,
    selected: &mut T,
    values: [T; 4],
) {
    ui.label(label);
    ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .selected_text(selected.to_string())
        .show_ui(ui, |ui| {
            for value in values {
                ui.selectable_value(selected, value, value.to_string());
            }
        });
}

pub(super) fn arguments(args: &mut Vec<String>, options: &Options, spawn: Spawn) {
    match spawn {
        Spawn::Default => (),
        Spawn::Center => args.push("--spawn-at-center".into()),
        Spawn::Exact(position) => {
            args.push("--spawn".into());
            args.extend(position.map(|v| v.to_string()));
        }
    }
    if options.mode != GameMode::default() {
        args.extend(["--game-mode".into(), options.mode.to_string()]);
    }
    if options.difficulty != Difficulty::default() {
        args.extend(["--difficulty".into(), options.difficulty.to_string()]);
    }
    for (flag, enabled) in [
        ("--hardcore", options.hardcore),
        ("--cheats", options.cheats),
        ("--bonus-chest", options.bonus_chest),
    ] {
        if enabled {
            args.push(flag.into());
        }
    }
    for (name, value) in options.rules.overrides() {
        args.extend(["--rule".into(), format!("{name}={value}")]);
    }
    if let Some(border) = options.border {
        args.extend(["--border".into(), border.size().to_string()]);
        args.extend(border.center().map(|v| v.to_string()));
        args.extend([
            "--border-damage".into(),
            border.damage_per_block().to_string(),
            border.safe_zone().to_string(),
        ]);
        args.extend([
            "--border-warning".into(),
            border.warning_blocks().to_string(),
            border.warning_time().to_string(),
        ]);
    }
}
