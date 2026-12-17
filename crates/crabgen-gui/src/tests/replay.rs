//! Replay desktop requests through the shared command renderer and CLI parser.
use clap::Parser;
use crabgen_app::action::{Request, Square};
use crabgen_app::command::arguments;
use crabgen_app::profile::{Dimension, Preset, WorldSettings};
use crabgen_app::selection::{Selection, Shape};
use crabgen_cli::Cli;
use std::path::Path;

fn custom() -> crabgen_app::save::fresh::Options {
    use crabgen_app::save::fresh::{Difficulty, GameMode, Options, WorldBorder};
    let mut opts = Options {
        mode: GameMode::Creative,
        cheats: true,
        bonus_chest: true,
        difficulty: Difficulty::Normal,
        border: Some(
            WorldBorder::new([-16.25, 511.5], 1600.0)
                .unwrap()
                .with_damage(0.3, 9.5)
                .unwrap()
                .with_warning(8, 500)
                .unwrap(),
        ),
        ..Options::default()
    };
    opts.rules.set("spawn_mobs", "false").unwrap();
    opts
}

fn shaped_request(area: Square, world: &Path) -> Request {
    Request::Create(crabgen_app::create::Request {
        area: Selection::centered(
            Shape::Ellipse,
            area.center,
            crabgen_app::selection::Size::Dimensions([448, 256]),
        )
        .unwrap(),
        world: world.to_owned(),
        name: "L'été 🦀".into(),
        threads: 3.try_into().unwrap(),
        data: "../A cache".into(),
        seed: i64::MIN,
        preset: Preset::Superflat,
        nether: Some(
            Selection::centered(
                Shape::Rectangle,
                [-32, 48],
                crabgen_app::selection::Size::Dimensions([64, 128]),
            )
            .unwrap(),
        ),
        end: Some(
            Selection::centered(
                Shape::Star,
                [1280, -64],
                crabgen_app::selection::Size::Side(128),
            )
            .unwrap(),
        ),
        structures: false,
        spawn: crabgen_app::create::Spawn::Exact([-11, -60, 512]),
        options: Box::new(custom()),
    })
}

#[test]
fn replay_through_the_cli_parser() {
    let area = Square {
        side: 512,
        center: [-16, 512],
    };
    let world = std::path::PathBuf::from("-L'été 🦀 $HOME");
    for request in [
        Request::Plan { area, world: None },
        Request::Plan {
            area,
            world: Some((
                WorldSettings {
                    preset: Preset::LargeBiomes,
                    structures: false,
                    ..WorldSettings::normal(i64::MIN)
                },
                Dimension::End,
            )),
        },
        Request::Benchmark {
            area,
            data: world.clone(),
            seeds: vec![i64::MIN, i64::MAX, 0],
            threads: 3.try_into().unwrap(),
        },
        shaped_request(area, &world),
        Request::Inspect(world.clone()),
        Request::Verify {
            area: Selection::centered(
                Shape::Circle,
                area.center,
                crabgen_app::selection::Size::Side(area.side),
            )
            .unwrap(),
            world,
            seed: i64::MIN,
            dimension: Dimension::End,
            preset: Preset::Amplified,
            structures: false,
        },
        Request::Versions,
    ] {
        let parsed = Cli::try_parse_from(arguments(&request).unwrap())
            .unwrap()
            .request()
            .unwrap();
        if let Request::Create(world) = &request {
            let mut other = world.clone();
            other.world = "second world".into();
            other.seed = i64::MAX;
            let batch = Request::Batch(crabgen_app::create::batch::Request {
                worlds: vec![world.clone(), other],
                budget: crabgen_app::create::batch::Budget::default(),
            });
            let result = Cli::try_parse_from(arguments(&batch).unwrap())
                .unwrap()
                .request()
                .unwrap();
            assert_eq!(result, Some(batch));
        }
        assert_eq!(parsed, Some(request));
    }
}
