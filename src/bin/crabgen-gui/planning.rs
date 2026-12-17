//! Extended Plan controls. Only the worker opens a selected save.
use crate::{form::Form, inputs, theme};
use crabgen::{
    action::{
        Request,
        selection::{Adjustment, Anchor, Request as Job},
    },
    profile::WorldSettings,
    selection::{Selection, Shape, Size, parse_size},
};
use eframe::egui::{ComboBox, TextEdit, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Center,
    Corners,
    Spawn,
    Border,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resize {
    None,
    Expand,
    Contract,
}

#[derive(Debug)]
pub(super) struct Planning {
    advanced: bool,
    saved: bool,
    shape: Shape,
    origin: Origin,
    radii: bool,
    extents: [String; 2],
    center: [String; 2],
    corners: [[String; 2]; 2],
    resize: Resize,
    change: String,
}

impl Default for Planning {
    fn default() -> Self {
        Self {
            advanced: false,
            saved: false,
            shape: Shape::Square,
            origin: Origin::Center,
            radii: false,
            extents: ["512".into(), "512".into()],
            center: ["0".into(), "0".into()],
            corners: [["-256".into(), "-256".into()], ["255".into(), "255".into()]],
            resize: Resize::None,
            change: "1c".into(),
        }
    }
}

fn point([x, z]: &[String; 2]) -> Result<[i32; 2], String> {
    let value = |raw: &str| {
        raw.trim()
            .parse()
            .map_err(|_| "Enter whole X and Z block coordinates.".to_owned())
    };
    Ok([value(x)?, value(z)?])
}

fn length(value: &str) -> Result<u32, String> {
    parse_size(value).map_err(|error| error.to_string())
}

impl Planning {
    pub(super) const fn active(&self) -> bool {
        self.advanced
    }

    fn size(&self) -> Result<Size, String> {
        let [x, z] = &self.extents;
        let width = length(x)?;
        Ok(match (self.shape.independent_axes(), self.radii) {
            (false, false) => Size::Side(width),
            (false, true) => Size::Radius(width),
            (true, false) => Size::Dimensions([width, length(z)?]),
            (true, true) => Size::Radii([width, length(z)?]),
        })
    }

    pub(super) fn stopped() -> Self {
        Self {
            saved: true,
            ..Self::default()
        }
    }

    pub(super) fn resolve(&self) -> Result<(Anchor, Adjustment), String> {
        let shape = self.shape;
        let adjustment = match self.resize {
            Resize::None => Adjustment::None,
            Resize::Expand => Adjustment::Expand(length(&self.change)?),
            Resize::Contract => Adjustment::Contract(length(&self.change)?),
        };
        let area = match self.origin {
            Origin::Center => Selection::centered(shape, point(&self.center)?, self.size()?),
            Origin::Corners => {
                Selection::corners(shape, point(&self.corners[0])?, point(&self.corners[1])?)
            }
            Origin::Spawn => {
                return Ok((
                    Anchor::Spawn {
                        shape,
                        size: self.size()?,
                    },
                    adjustment,
                ));
            }
            Origin::Border => return Ok((Anchor::Border(shape), adjustment)),
        };
        let adjusted = area
            .and_then(|area| adjustment.apply(area))
            .map_err(|error| error.to_string())?;
        Ok((Anchor::Area(adjusted), Adjustment::None))
    }
}

pub(super) fn request(form: &mut Form) -> Result<Request, String> {
    let (anchor, adjustment) = form.planning.resolve()?;
    if form.planning.saved {
        return Ok(Request::Selection(Job::Existing {
            path: form.world_path()?,
            dimension: form.dimension,
            anchor,
            adjustment,
        }));
    }
    let Anchor::Area(area) = anchor else {
        return Err("Choose a stopped world to use this anchor.".into());
    };
    let world = if form.seeded {
        Some((
            WorldSettings {
                preset: form.preset,
                structures: form.structures,
                ..WorldSettings::normal(form.seed.resolve()?)
            },
            form.dimension,
        ))
    } else {
        None
    };
    Ok(Request::Selection(Job::Area { area, world }))
}

fn edit(ui: &mut Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
}

fn pair(ui: &mut Ui, labels: [&str; 2], values: &mut [String; 2]) {
    ui.columns(2, |columns| {
        for (col, (label, value)) in columns.iter_mut().zip(labels.into_iter().zip(values)) {
            edit(col, label, value);
        }
    });
}

fn choices<T: Copy + PartialEq>(ui: &mut Ui, label: &str, value: &mut T, options: &[(T, &str)]) {
    ui.label(label);
    let current = options
        .iter()
        .find(|(option, _)| option == value)
        .map_or("", |(_, text)| *text);
    ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .selected_text(current)
        .show_ui(ui, |ui| {
            for &(option, text) in options {
                ui.selectable_value(value, option, text);
            }
        });
}

fn anchor_fields(ui: &mut Ui, p: &mut Planning) {
    let anchors = [
        (Origin::Center, "Center"),
        (Origin::Corners, "Corners"),
        (Origin::Spawn, "World spawn"),
        (Origin::Border, "World border"),
    ];
    if !p.saved && matches!(p.origin, Origin::Spawn | Origin::Border) {
        p.origin = Origin::Center;
    }
    ui.columns(2, |cols| {
        choices(
            &mut cols[0],
            "Shape",
            &mut p.shape,
            &Shape::ALL.map(|shape| (shape, shape.name())),
        );
        choices(
            &mut cols[1],
            "Anchor",
            &mut p.origin,
            if p.saved { &anchors } else { &anchors[..2] },
        );
    });
    if matches!(p.origin, Origin::Center | Origin::Spawn) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut p.radii, false, "Full size");
            ui.selectable_value(&mut p.radii, true, "Radius");
        });
        if p.shape.independent_axes() {
            pair(
                ui,
                if p.radii {
                    ["X radius", "Z radius"]
                } else {
                    ["Width", "Depth"]
                },
                &mut p.extents,
            );
        } else {
            edit(
                ui,
                if p.radii { "Radius" } else { "Side" },
                &mut p.extents[0],
            );
        }
    }
    match p.origin {
        Origin::Center => pair(ui, ["Center X", "Center Z"], &mut p.center),
        Origin::Corners => {
            pair(ui, ["First X", "First Z"], &mut p.corners[0]);
            pair(ui, ["Opposite X", "Opposite Z"], &mut p.corners[1]);
            theme::note(ui, "Both corner blocks belong to the framing box.");
        }
        Origin::Spawn => theme::note(ui, "Use the saved spawn in its own dimension."),
        Origin::Border => theme::note(ui, "Use this dimension’s stationary world border."),
    }
}

pub(super) fn fields(ui: &mut Ui, form: &mut Form) -> bool {
    let p = &mut form.planning;
    ui.checkbox(&mut p.advanced, "More selection options");
    if !p.advanced {
        return false;
    }
    theme::title(ui, "Selection");
    ui.checkbox(&mut p.saved, "Read a stopped world");
    if p.saved {
        inputs::folder(ui, "World folder", &mut form.world);
        inputs::dimension(ui, &mut form.dimension);
    }
    shape_fields(ui, p);
    if !p.saved {
        ui.separator();
        inputs::plan(ui, form);
    }
    true
}

pub(super) fn shape_fields(ui: &mut Ui, p: &mut Planning) {
    anchor_fields(ui, p);
    ui.columns(2, |cols| {
        choices(
            &mut cols[0],
            "Adjustment",
            &mut p.resize,
            &[
                (Resize::None, "None"),
                (Resize::Expand, "Expand"),
                (Resize::Contract, "Contract"),
            ],
        );
        if p.resize != Resize::None {
            edit(&mut cols[1], "Per edge", &mut p.change);
        }
    });
    theme::note(
        ui,
        "Coordinates use blocks. Sizes accept 10k for 10,000 blocks or 32c for 32 chunks.",
    );
}

pub(super) fn coverage(ui: &mut Ui, form: &Form) {
    let Ok((anchor, _)) = form.planning.resolve() else {
        return;
    };
    theme::card(ui, |ui| {
        theme::tag(ui, "COVERAGE");
        if let Anchor::Area(area) = anchor {
            let [w, d] = area.dimensions();
            let [x, z] = area.center();
            ui.label(format!("{} · {w} × {d} blocks", area.shape()));
            theme::note(ui, format!("Centered at ({x}, {z})"));
            if area.z().start().abs_diff(*area.z().end()) < 1024
                || matches!(area.shape(), Shape::Square | Shape::Rectangle)
            {
                ui.label(format!("{} chunks", crate::grouped(area.chunk_count())));
            } else {
                theme::note(ui, "Calculate the plan for an exact chunk count.");
            }
        }
        if form.planning.saved {
            theme::note(
                ui,
                "Calculate the plan to read existing terrain coverage. Keep the world stopped.",
            );
        }
    });
}

fn extent(args: &mut Vec<String>, size: Size) {
    match size {
        Size::Side(n) => args.extend(["--side".into(), n.to_string()]),
        Size::Radius(n) => args.extend(["--radius".into(), n.to_string()]),
        Size::Radii([x, z]) => args.extend(["--radii".into(), x.to_string(), z.to_string()]),
        Size::Dimensions([x, z]) => args.extend([
            "--width".into(),
            x.to_string(),
            "--depth".into(),
            z.to_string(),
        ]),
    }
}

fn area_args(args: &mut Vec<String>, area: Selection) {
    args.extend([
        "--shape".into(),
        area.shape().to_string(),
        "--center".into(),
    ]);
    args.extend(area.center().map(|x| x.to_string()));
    let size = area.dimensions();
    if size[0] == size[1] {
        extent(args, Size::Side(size[0]));
    } else {
        extent(args, Size::Dimensions(size));
    }
}

pub(super) fn arguments(job: &Job, args: &mut Vec<String>) -> Result<(), &'static str> {
    args.push("plan".into());
    match job {
        Job::Area { area, world } => {
            area_args(args, *area);
            if let Some((settings, dimension)) = world {
                args.extend([
                    "--seed".into(),
                    settings.seed.to_string(),
                    "--game-version".into(),
                    settings.version.to_string(),
                    "--dimension".into(),
                    dimension.to_string(),
                    "--preset".into(),
                    settings.preset.to_string(),
                ]);
                if !settings.structures {
                    args.push("--no-structures".into());
                }
            }
        }
        Job::Existing {
            path,
            dimension,
            anchor,
            adjustment,
        } => {
            let name = path.to_str().ok_or("Copy requires a Unicode path.")?;
            args.extend([
                format!("--world={name}"),
                "--dimension".into(),
                dimension.to_string(),
            ]);
            anchor_args(args, anchor, *adjustment);
        }
    }
    Ok(())
}

pub(super) fn anchor_args(args: &mut Vec<String>, anchor: &Anchor, adjustment: Adjustment) {
    match anchor {
        Anchor::Area(area) => area_args(args, *area),
        Anchor::Spawn { shape, size } => {
            args.extend(["--shape".into(), shape.to_string(), "--spawn".into()]);
            extent(args, *size);
        }
        Anchor::Border(shape) => {
            args.extend(["--shape".into(), shape.to_string(), "--border".into()]);
        }
    }
    match adjustment {
        Adjustment::Expand(n) => args.extend(["--expand".into(), n.to_string()]),
        Adjustment::Contract(n) => args.extend(["--contract".into(), n.to_string()]),
        Adjustment::None => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn replay(form: &mut Form) {
        let expected = form.request().unwrap();
        let Request::Selection(job) = &expected else {
            panic!("expected a shape plan")
        };
        let mut args = vec!["crabgen".to_owned()];
        arguments(job, &mut args).unwrap();
        let parsed = crate::cli::Cli::try_parse_from(&args)
            .unwrap()
            .request()
            .unwrap();
        assert_eq!(parsed, Some(expected), "{args:?}");
    }

    #[test]
    fn all_shapes_replay_the_resolved_request() {
        let mut form = Form::default();
        form.planning.advanced = true;
        form.planning.center = ["-512".into(), "-16".into()];
        form.planning.extents = ["10k".into(), "3c".into()];
        form.planning.resize = Resize::Expand;
        for shape in Shape::ALL {
            form.planning.shape = shape;
            replay(&mut form);
        }
        form.seeded = true;
        form.seed.text = "-123".into();
        form.structures = false;
        form.planning.shape = Shape::Ellipse;
        form.planning.radii = true;
        replay(&mut form);
        form.planning.origin = Origin::Corners;
        replay(&mut form);
    }

    #[test]
    fn stopped_world_requests_replay_without_opening_the_save() {
        let mut form = Form::default();
        form.planning.advanced = true;
        form.planning.saved = true;
        form.world = "No such folder/O'Brien".into();
        form.planning.resize = Resize::Contract;
        for origin in [
            Origin::Center,
            Origin::Corners,
            Origin::Spawn,
            Origin::Border,
        ] {
            form.planning.origin = origin;
            for shape in [Shape::Square, Shape::Ellipse] {
                form.planning.shape = shape;
                for radii in [true, false] {
                    form.planning.radii = radii;
                    replay(&mut form);
                }
            }
        }
    }

    #[test]
    fn disabled_advanced_controls_preserve_the_simple_form() {
        let mut form = Form::default();
        form.planning.extents[0] = "bad".into();
        form.planning.advanced = true;
        assert!(form.request().is_err());
        form.planning.advanced = false;
        assert!(matches!(form.request(), Ok(Request::Plan { .. })));
    }

    #[test]
    fn extended_plan_and_copy_stay_visible_at_supported_widths() {
        use eframe::egui::{Context, Pos2, RawInput, Rect, Shape as Paint, vec2};
        for width in [640., 929., 1030.] {
            let ctx = Context::default();
            theme::configure(&ctx);
            let mut app = crate::Desktop::default();
            app.form.planning.advanced = true;
            app.form.planning.shape = Shape::Ellipse;
            app.form.planning.resize = Resize::Expand;
            app.form.planning.saved = true;
            app.form.world = "Stopped world".into();
            for origin in [
                Origin::Center,
                Origin::Corners,
                Origin::Spawn,
                Origin::Border,
            ] {
                app.form.planning.origin = origin;
                let frame = || RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1350.0))),
                    ..RawInput::default()
                };
                // These layout checks have no graphics backend.
                ctx.run_ui(frame(), |ui| app.draw(ui))
                    .textures_delta
                    .clear();
                let mut output = ctx.run_ui(frame(), |ui| app.draw(ui));
                output.textures_delta.clear();
                for label in ["Shape", "Anchor", "Calculate plan", "Copy command"] {
                    assert!(
                        output.shapes.iter().any(|item| {
                            matches!(&item.shape,Paint::Text(t) if t.galley.text()==label
                          && t.pos.x>=0. && t.pos.x+t.galley.size().x<=width && t.pos.y<1330.)
                        }),
                        "{label}, {width}, {origin:?}"
                    );
                }
            }
        }
    }
}
