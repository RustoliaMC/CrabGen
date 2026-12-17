//! Data entry for each action.

use crate::{
    form::{ExtraArea, Form, Mode, Outline, Seed},
    theme::{self, CORAL, MUTED},
};
use crabgen_app::profile::{Dimension, Preset};
use eframe::egui::{ComboBox, RichText, TextEdit, Ui};

fn coordinates(ui: &mut Ui, side: &mut String, x: &mut String, z: &mut String) {
    ui.columns(3, |cols| {
        for (col, (label, value)) in
            cols.iter_mut()
                .zip([("Side (blocks)", side), ("Center X", x), ("Center Z", z)])
        {
            col.label(label);
            col.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
        }
    });
}

fn outline(ui: &mut Ui, value: &mut Outline) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Shape");
        ComboBox::from_id_salt("target-shape")
            .selected_text(value.shape.name())
            .show_ui(ui, |ui| {
                for shape in crabgen_app::selection::Shape::ALL {
                    ui.selectable_value(&mut value.shape, shape, shape.name());
                }
            });
        if value.shape.independent_axes() {
            ui.label("Depth (blocks)");
            ui.add(
                TextEdit::singleline(&mut value.depth)
                    .desired_width(68.0)
                    .hint_text("Side"),
            );
        }
    });
}

fn additional(ui: &mut Ui, label: &str, area: &mut ExtraArea) {
    if area.enabled {
        ui.push_id(label, |ui| {
            ui.label(format!("{label} selection"));
            outline(ui, &mut area.outline);
            coordinates(ui, &mut area.side, &mut area.x, &mut area.z);
        });
    }
}

pub(super) fn fields(ui: &mut Ui, form: &mut Form) {
    if form.mode == Mode::Plan && crate::planning::fields(ui, form) {
        return;
    }
    if form.mode.has_square() {
        theme::title(
            ui,
            if form.mode == Mode::Create {
                "Overworld selection"
            } else if form.mode == Mode::Verify {
                "Verification area"
            } else {
                "Square selection"
            },
        );
        if matches!(form.mode, Mode::Create | Mode::Verify) {
            outline(ui, &mut form.outline);
        }
        coordinates(ui, &mut form.side, &mut form.x, &mut form.z);
        ui.horizontal_wrapped(|ui| {
            theme::note(ui, "Side");
            let choices = if form.mode == Mode::Create {
                ["64", "128", "256", "512"]
            } else {
                ["256", "512", "1024", "2048"]
            };
            for length in choices {
                if ui.selectable_label(form.side == length, length).clicked() {
                    length.clone_into(&mut form.side);
                }
            }
        });
        ui.separator();
    }
    match form.mode {
        Mode::Plan => plan(ui, form),
        Mode::Benchmark => benchmark(ui, form),
        Mode::Create => create(ui, form),
        Mode::Batch => form.queue.fields(ui),
        Mode::Inspect | Mode::Verify => world(ui, form),
        Mode::Maintain => {
            form.maintenance.fields(ui, &mut form.world);
            if form.maintenance.expanding() {
                resources(ui, form);
            }
        }
        Mode::Versions => {
            theme::title(ui, "Available profiles");
            theme::note(
                ui,
                "Check which game versions and operations this build supports.",
            );
        }
    }
}

pub(super) fn plan(ui: &mut Ui, form: &mut Form) {
    ui.checkbox(&mut form.seeded, "Include world settings");
    if !form.seeded {
        theme::note(
            ui,
            "Count every chunk the selection covers. Add a seed to include world settings in your plan.",
        );
        return;
    }
    seed_field(ui, &mut form.seed);
    ui.columns(2, |cols| {
        dimension(&mut cols[0], &mut form.dimension);
        preset(&mut cols[1], &mut form.preset);
    });
    ui.checkbox(&mut form.structures, "Generate structures");
}

pub(super) fn dimension(ui: &mut Ui, selection: &mut Dimension) {
    ui.label("Dimension");
    ComboBox::from_id_salt("dimension")
        .width(ui.available_width())
        .selected_text(selection.to_string())
        .show_ui(ui, |ui| {
            for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                ui.selectable_value(selection, dim, dim.to_string());
            }
        });
}

fn preset(ui: &mut Ui, selection: &mut Preset) {
    ui.label("Overworld preset");
    ComboBox::from_id_salt("preset")
        .width(ui.available_width())
        .selected_text(selection.to_string())
        .show_ui(ui, |ui| {
            for preset in [
                Preset::Normal,
                Preset::LargeBiomes,
                Preset::Amplified,
                Preset::Superflat,
            ] {
                ui.selectable_value(selection, preset, preset.to_string());
            }
        });
}

fn seed_field(ui: &mut Ui, seed: &mut Seed) {
    ui.horizontal(|ui| {
        ui.label("Seed");
        ui.add(
            TextEdit::singleline(&mut seed.text)
                .hint_text("Number, text or random")
                .desired_width((ui.available_width() - 104.0).max(60.0)),
        );
        if ui.button("Random").clicked() {
            seed.reroll();
        }
    });
    match seed.resolve() {
        Ok(value) if seed.text != value.to_string() => {
            theme::note(ui, format!("Resolved seed   {value}"));
        }
        Ok(_) => {}
        Err(message) => {
            ui.colored_label(CORAL, message);
        }
    }
}

pub(super) fn folder(ui: &mut Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(value)
                .desired_width((ui.available_width() - 96.0).max(60.0))
                .hint_text("Path to folder"),
        );
        if ui.button("Browse").clicked()
            && let Some(path) = rfd::FileDialog::new().set_title(label).pick_folder()
        {
            if let Some(path) = path.to_str() {
                path.clone_into(value);
            } else {
                let _ = rfd::MessageDialog::new()
                    .set_title("Unsupported folder name")
                    .set_description("Choose a folder with a Unicode path.")
                    .show();
            }
        }
    });
}

fn create(ui: &mut Ui, form: &mut Form) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut form.creation.nether.enabled, "Include the Nether");
        ui.checkbox(&mut form.creation.end.enabled, "Include the End");
    });
    if form.creation.nether.enabled || form.creation.end.enabled {
        theme::note(ui, "Use the block coordinates of each dimension.");
        additional(ui, "Nether", &mut form.creation.nether);
        additional(ui, "End", &mut form.creation.end);
    }
    ui.separator();
    theme::title(ui, "New world");
    ui.colored_label(CORAL, "Experimental · Partial vanilla parity");
    theme::note(
        ui,
        "Up to 32 chunks per axis. Unsupported placements stop creation.",
    );
    folder(ui, "Parent folder", &mut form.creation.parent);
    ui.label("World and new folder name");
    ui.add(TextEdit::singleline(&mut form.creation.name).desired_width(f32::INFINITY));
    resources(ui, form);
    seed_field(ui, &mut form.creation.seed);
    preset(ui, &mut form.preset);
    ui.checkbox(&mut form.structures, "Generate structures");
    form.creation
        .setup
        .edit(ui, &mut form.creation.spawn_at_center);
}

fn resources(ui: &mut Ui, form: &mut Form) {
    folder(ui, "26.4 data cache", &mut form.cache);
    ui.horizontal(|ui| {
        ui.label("CPU workers");
        ui.add(TextEdit::singleline(&mut form.threads).desired_width(56.0));
        if form.mode == Mode::Benchmark {
            theme::note(ui, "Shared across seeds");
        }
    });
}

fn benchmark(ui: &mut Ui, form: &mut Form) {
    resources(ui, form);
    seed_field(ui, &mut form.seed);
    let mut remove = None;
    for (i, seed) in form.extra.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.vertical(|ui| seed_field(ui, seed));
            });
        });
    }
    if let Some(i) = remove {
        form.extra.remove(i);
    }
    if ui.button("+  Add seed").clicked() {
        form.extra.push(Seed::new(""));
    }
    theme::note(
        ui,
        "Carved terrain in memory. No structures, decoration, lighting, entities or save files.",
    );
}

fn world(ui: &mut Ui, form: &mut Form) {
    theme::title(ui, "Stopped world");
    folder(ui, "Folder containing level.dat", &mut form.world);
    if form.mode == Mode::Inspect {
        form.inspection.fields(ui);
    }
    if form.mode == Mode::Verify {
        ui.label("Expected seed");
        ui.add(
            TextEdit::singleline(&mut form.expected_seed)
                .desired_width(f32::INFINITY)
                .hint_text("Signed number from Inspect"),
        );
        ui.columns(2, |cols| {
            dimension(&mut cols[0], &mut form.verify_dimension);
            preset(&mut cols[1], &mut form.expected_preset);
        });
        ui.checkbox(&mut form.expected_structures, "Expect structures");
    }
    ui.label(
        RichText::new(
            "Close Minecraft before reading the world. Use a stock Java 26.4 Overworld preset.",
        )
        .size(14.0)
        .color(MUTED),
    );
}
