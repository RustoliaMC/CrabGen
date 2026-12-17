//! Copy command must replay the same action as its button.
use super::*;
use clap::Parser;

fn replay(request: &Request) {
    let args = crate::command::arguments(request).unwrap();
    let actual = crate::cli::Cli::try_parse_from(&args)
        .unwrap()
        .request()
        .unwrap()
        .unwrap();
    assert_eq!(&actual, request, "{args:?}");
}

#[test]
fn edit_forms_always_preview_and_confirmed_commands_are_distinct() {
    let mut form = Maintenance {
        dimension: Dimension::End,
        ..Maintenance::default()
    };
    for kind in [Kind::Trim, Kind::Compact, Kind::Recover] {
        form.kind = kind;
        for filtered in [true, false] {
            form.filtered = filtered;
            for side in [Side::Outside, Side::Inside] {
                form.side = side;
                let request = form.request("-Stopped world".into()).unwrap();
                replay(&request);
                if kind == Kind::Trim {
                    let args = crate::command::arguments(&request).unwrap();
                    assert_eq!(args.iter().any(|v| v == "--all-inhabited"), !filtered);
                    assert_eq!(args.iter().any(|v| v == "--max-inhabited-time"), filtered);
                }
                let confirmed = match request {
                    Request::Maintenance(maintenance::Request::Edit {
                        world,
                        dimension,
                        change,
                        mode: Mode::Preview(_),
                    }) => maintenance::Request::Edit {
                        world,
                        dimension,
                        change,
                        mode: Mode::Apply("ab".repeat(32).parse().unwrap()),
                    },
                    Request::Maintenance(maintenance::Request::Pending(world)) => {
                        maintenance::Request::Recover(world)
                    }
                    _ => panic!("expected read-only form"),
                };
                replay(&Request::Maintenance(confirmed));
            }
        }
    }
}

#[test]
fn malformed_filters_block_trim_only() {
    let mut form = Maintenance {
        kind: Kind::Trim,
        ticks: "-1".into(),
        ..Maintenance::default()
    };
    assert!(form.request("world".into()).is_err());
    form.filtered = false;
    assert!(form.request("world".into()).is_ok());
}
