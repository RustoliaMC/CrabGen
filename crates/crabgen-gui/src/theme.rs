//! Palette and shared desktop widgets.

use eframe::egui::{self, Button, Color32, FontId, RichText, Stroke, TextStyle, Ui, vec2};

pub(super) const BASE: Color32 = Color32::from_rgb(16, 24, 31);
pub(super) const PANEL: Color32 = Color32::from_rgb(24, 36, 45);
pub(super) const MINT: Color32 = Color32::from_rgb(107, 226, 189);
pub(super) const CORAL: Color32 = Color32::from_rgb(255, 142, 110);
pub(super) const TEXT: Color32 = Color32::from_rgb(235, 241, 244);
pub(super) const MUTED: Color32 = Color32::from_rgb(167, 186, 198);
pub(super) const LINE: Color32 = Color32::from_rgb(49, 68, 80);
const EMPHASIS: Color32 = Color32::from_rgb(30, 69, 68);

pub(super) fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.button_padding = vec2(12.0, 7.0);
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(14.0));
        let v = &mut style.visuals;
        v.panel_fill = BASE;
        v.window_fill = PANEL;
        v.extreme_bg_color = BASE;
        v.faint_bg_color = PANEL;
        v.selection.bg_fill = EMPHASIS;
        v.selection.stroke = Stroke::new(1.5, MINT);
        v.widgets.noninteractive.fg_stroke.color = TEXT;
        v.widgets.noninteractive.bg_stroke.color = LINE;
        for (w, bg, fg) in [
            (&mut v.widgets.inactive, LINE, TEXT),
            (&mut v.widgets.hovered, EMPHASIS, MINT),
            (&mut v.widgets.active, EMPHASIS, MINT),
            (&mut v.widgets.open, EMPHASIS, TEXT),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.fg_stroke.color = fg;
            w.corner_radius = 6.into();
        }
    });
}

pub(super) fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(12)
        .stroke(Stroke::new(1.0, LINE))
        .inner_margin(20)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(add);
        });
}

pub(super) fn tag(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(12.0).strong().color(MINT));
}

pub(super) fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(14.0).color(MUTED));
}

pub(super) fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(20.0).color(TEXT));
}

pub(super) fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).strong().color(BASE))
        .fill(MINT)
        .stroke(Stroke::NONE)
        .corner_radius(7)
}

pub(super) fn header(ui: &mut Ui) {
    ui.horizontal(|ui| {
        logo(ui);
        ui.label(RichText::new("CrabGen").size(26.0).strong().color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::Frame::new()
                .fill(EMPHASIS)
                .inner_margin(egui::Margin::symmetric(11, 6))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.label(RichText::new("JAVA   26.4").strong().size(13.0).color(MINT));
                });
            note(ui, "Offline tools");
        });
    });
}

fn logo(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(45.0, 33.0), egui::Sense::hover());
    let origin = area.min;
    let painter = ui.painter();
    for (x, y, w, h) in [
        (0., 0., 1., 3.),
        (2., 0., 1., 3.),
        (12., 0., 1., 3.),
        (14., 0., 1., 3.),
        (0., 2., 3., 2.),
        (12., 2., 3., 2.),
        (2., 3., 2., 2.),
        (11., 3., 2., 2.),
        (5., 1., 1., 2.),
        (9., 1., 1., 2.),
        (4., 3., 7., 5.),
        (3., 5., 9., 2.),
        (2., 6., 2., 1.),
        (11., 6., 2., 1.),
        (1., 7., 1., 2.),
        (13., 7., 1., 2.),
        (4., 8., 1., 1.),
        (10., 8., 1., 1.),
        (3., 9., 1., 1.),
        (11., 9., 1., 1.),
    ] {
        let r = egui::Rect::from_min_size(origin + vec2(x, y) * 3.0, vec2(w, h) * 3.0);
        painter.rect_filled(r, 0, CORAL);
    }
    for x in [5.0, 9.0] {
        painter.rect_filled(
            egui::Rect::from_min_size(origin + vec2(x, 4.0) * 3.0, vec2(3.0, 3.0)),
            0,
            BASE,
        );
    }
}
