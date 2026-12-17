//! Exercise the native screens without a display or a platform clipboard.

mod replay;

use super::*;
use egui::{Context, Event, FullOutput, Pos2, RawInput, Rect, Shape, vec2};

fn frame(ctx: &Context, app: &mut Desktop, events: Vec<Event>, width: f32) -> FullOutput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1350.0))),
        events,
        ..RawInput::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        app.poll(ui.ctx());
        app.draw(ui);
    });
    // These interaction tests have no graphics backend.
    output.textures_delta.clear();
    output
}

fn locate(output: &FullOutput, label: &str) -> Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing {label}"))
}

fn click(ctx: &Context, app: &mut Desktop, label: &str) -> FullOutput {
    let output = frame(ctx, app, vec![], 1030.0);
    let pos = locate(&output, label);
    let press = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        ctx,
        app,
        vec![Event::PointerMoved(pos), press(true)],
        1030.0,
    );
    frame(ctx, app, vec![press(false)], 1030.0)
}

#[test]
fn actual_widgets_drive_coverage_and_clipboard() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "1024");
    assert_eq!(app.form.side, "1024");
    let out = click(&ctx, &mut app, "Copy command");
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s=="crabgen plan 1024 0 0"))
    );
    click(&ctx, &mut app, "Include world settings");
    assert!(app.form.seeded);
    click(&ctx, &mut app, "Benchmark");
    assert_eq!(app.form.mode, Mode::Benchmark);
    click(&ctx, &mut app, "+  Add seed");
    assert_eq!(app.form.extra.len(), 1);
    click(&ctx, &mut app, "Remove");
    assert_eq!(app.form.extra.len(), 0);
}

#[test]
fn inspect_options_drive_copied_commands() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.world = "-A test world".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "Inspect");
    for (label, expected) in [
        ("Inventory", "--inventory"),
        ("Region", "--region 0 0"),
        ("Selection", "--shape square"),
        ("Metadata", "inspect --"),
    ] {
        click(&ctx, &mut app, label);
        let output = click(&ctx, &mut app, "Copy command");
        assert!(
            output.platform_output.commands.iter().any(|c| {
                matches!(c, egui::OutputCommand::CopyText(s)
                    if s.contains(expected) && s.ends_with("-- '-A test world'"))
            }),
            "{label}"
        );
    }
}

#[test]
fn maintenance_tabs_copy_only_read_only_commands_before_review() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.world = "Stopped test".into();
    app.form.cache = "Cache for 26.4".into();
    app.form.threads = "2".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "Maintain");
    for (label, verb) in [
        ("Compact", "compact"),
        ("Trim", "trim"),
        ("Expand", "expand"),
        ("Recover", "recover"),
    ] {
        click(&ctx, &mut app, label);
        let output = click(&ctx, &mut app, "Copy command");
        let copied = output
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.as_str()),
                _ => None,
            })
            .unwrap();
        assert!(copied.starts_with(&format!("crabgen {verb} ")));
        assert!(copied.contains("--dry-run"));
        assert!(!copied.contains("--confirm"));
        if verb == "expand" {
            locate(&output, "Preview expansion");
            assert!(copied.contains("--data=Cache for 26.4"));
            assert!(copied.contains("--threads 2"));
            assert!(copied.contains("--shape square"));
        }
        if verb == "trim" {
            assert!(copied.contains("--outside"));
            assert!(copied.contains("--max-inhabited-time 0"));
        }
    }
}

#[test]
fn all_screens_fit_supported_widths() {
    for width in [640.0, 929.0, 1030.0] {
        let ctx = Context::default();
        theme::configure(&ctx);
        let mut app = Desktop::default();
        app.form.seeded = true;
        app.form.world = "A test world".into();
        app.form.creation.parent = "My worlds".into();
        app.form.expected_seed = i64::MIN.to_string();
        app.form.cache = "My data".into();
        app.form.mode = Mode::Create;
        let Request::Create(job) = app.form.request().unwrap() else {
            panic!("expected creation");
        };
        app.form.queue.worlds.push(job);
        for mode in Mode::ALL {
            app.form.mode = mode;
            frame(&ctx, &mut app, vec![], width);
            let mut out = frame(&ctx, &mut app, vec![], width);
            for label in [mode.submit(), "Copy command"] {
                // On a narrow screen the cards are stacked in a vertical
                // scroll area. Verify the control can actually be reached.
                for _ in 0..10 {
                    if out.shapes.iter().any(|item| matches!(&item.shape,
                        Shape::Text(t) if t.galley.text() == label && (190.0..1320.0).contains(&t.pos.y))) {
                        break;
                    }
                    out = frame(
                        &ctx,
                        &mut app,
                        vec![
                            Event::PointerMoved(Pos2::new(width * 0.5, 700.0)),
                            Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                phase: egui::TouchPhase::Move,
                                source: egui::MouseWheelSource::Trackpad,
                                delta: vec2(0.0, -180.0),
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        width,
                    );
                }
                let pos = locate(&out, label);
                assert!(
                    pos.x > 0.0 && pos.x < width && (190.0..1330.0).contains(&pos.y),
                    "{mode:?}: {label} at {pos:?}"
                );
            }
        }
    }
}

#[test]
fn create_controls_hold_the_resolved_seed_and_copy_the_destination() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.cache = "Local data".into();
    app.form.preset = crabgen_app::profile::Preset::Superflat;
    app.form.creation.parent = "Worlds".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "Create");
    click(&ctx, &mut app, "Start spawn search in the center chunk");
    click(&ctx, &mut app, "Generate structures");
    click(&ctx, &mut app, "Include the Nether");
    click(&ctx, &mut app, "Include the End");
    click(&ctx, &mut app, "Random");
    let Some(Request::Create(job)) = app.last.as_ref() else {
        panic!("Missing create request")
    };
    assert_eq!(job.preset, crabgen_app::profile::Preset::Superflat);
    assert_eq!(job.nether, job.end);
    assert_eq!(job.end.unwrap().dimensions(), [128, 128]);
    assert_eq!(job.spawn, crabgen_app::create::Spawn::Center);
    assert!(!job.structures);
    assert_eq!(
        job.world,
        std::path::Path::new("Worlds").join("CrabGen world")
    );
    let expected = Shell::local()
        .render(&Request::Create(job.clone()))
        .unwrap();
    let output = click(&ctx, &mut app, "Copy command");
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(text) if *text == expected))
    );
    app.form.creation.name = "../other".to_owned();
    assert!(app.form.request().is_err());
}

#[test]
fn creation_settings_validate_and_replay_as_one_job() {
    use crabgen_app::save::fresh::Difficulty;
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.mode = Mode::Create;
    app.form.cache = "Data".into();
    app.form.creation.parent = "Worlds".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "World settings");
    for _ in 0..16 {
        frame(&ctx, &mut app, vec![], 1030.0);
    }
    click(&ctx, &mut app, "Allow cheats");
    click(&ctx, &mut app, "Bonus chest");
    click(&ctx, &mut app, "Set exact spawn");
    let Request::Create(req) = app.form.request().unwrap() else {
        panic!("missing request")
    };
    assert!(req.options.cheats && req.options.bonus_chest);
    assert_eq!(req.spawn, crabgen_app::create::Spawn::Exact([0, 64, 0]));
    let command = Shell::local().render(&Request::Create(req)).unwrap();
    assert!(command.contains("--spawn 0 64 0"));
    assert!(command.contains("--cheats --bonus-chest"));
    click(&ctx, &mut app, "Hardcore");
    let Request::Create(req) = app.form.request().unwrap() else {
        panic!("missing request")
    };
    assert!(req.options.hardcore);
    assert!(!req.options.cheats && !req.options.bonus_chest);
    assert_eq!(req.options.difficulty, Difficulty::Hard);
}

#[test]
fn queue_freezes_each_create_form_and_replays_shared_limits() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.mode = Mode::Create;
    app.form.creation.parent = "New saves".into();
    app.form.cache = "My cache".into();
    app.form.creation.name = "First".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "Add to batch");
    app.form.creation.name = "Second".into();
    app.form.side = "128".into();
    click(&ctx, &mut app, "Add to batch");
    click(&ctx, &mut app, "Batch");
    assert_eq!(app.form.mode, Mode::Batch);
    let Request::Batch(req) = app.form.request().unwrap() else {
        panic!("expected batch");
    };
    assert_eq!(req.worlds.len(), 2);
    assert_eq!(req.worlds[0].name, "First");
    assert_eq!(req.worlds[0].area.dimensions(), [512, 512]);
    assert_eq!(req.worlds[1].area.dimensions(), [128, 128]);
    let out = click(&ctx, &mut app, "Copy command");
    assert!(out.platform_output.commands.iter().any(|cmd|matches!(cmd,egui::OutputCommand::CopyText(text) if text.starts_with("crabgen batch ") && text.contains(" --next create "))));
    click(&ctx, &mut app, "Remove");
    assert_eq!(app.form.queue.worlds[0].name, "Second");
    click(&ctx, &mut app, "Clear queue");
    assert!(app.form.request().is_err());
}

#[test]
fn choose_an_ellipse_and_reuse_it_for_verification() {
    let ctx = Context::default();
    theme::configure(&ctx);
    let mut app = Desktop::default();
    app.form.cache = "Data".into();
    app.form.creation.parent = "Worlds".into();
    app.form.side = "128".into();
    frame(&ctx, &mut app, vec![], 1030.0);
    click(&ctx, &mut app, "Create");
    click(&ctx, &mut app, "square");
    for _ in 0..8 {
        frame(&ctx, &mut app, vec![], 1030.0);
    }
    click(&ctx, &mut app, "ellipse");
    let view = frame(&ctx, &mut app, vec![], 1030.0);
    locate(&view, "Depth (blocks)");
    app.form.outline.depth = "80".into();
    let Request::Create(job) = app.form.request().unwrap() else {
        panic!("missing request")
    };
    assert_eq!(job.area.chunk_count(), 44);
    app.form.world = "A stopped save".into();
    app.form.expected_seed = job.seed.to_string();
    app.form.mode = Mode::Verify;
    app.form.show_area(job.area);
    let output = click(&ctx, &mut app, "Copy command");
    assert!(output.platform_output.commands.iter().any(|c| {
        matches!(c, egui::OutputCommand::CopyText(s)
                if s.contains("--shape ellipse --depth 80") && s.ends_with("128 0 0"))
    }));
}
