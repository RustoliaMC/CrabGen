//! Copy command must replay the same action as its button.
use super::*;
use clap::Parser;

fn replay(request: &Request) {
    let args = crabgen_app::command::arguments(request).unwrap();
    let actual = crabgen_cli::Cli::try_parse_from(&args)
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
    let input = Form {
        world: "-Stopped world".into(),
        cache: "-Cache with spaces".into(),
        threads: "2".into(),
        ..Form::default()
    };
    for kind in [Kind::Trim, Kind::Compact, Kind::Recover, Kind::Expand] {
        form.kind = kind;
        for filtered in [true, false] {
            form.filtered = filtered;
            for side in [Side::Outside, Side::Inside] {
                form.side = side;
                let request = form.request(&input).unwrap();
                replay(&request);
                if kind == Kind::Trim {
                    let args = crabgen_app::command::arguments(&request).unwrap();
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
                    Request::Maintenance(maintenance::Request::Expand {
                        request,
                        confirm: None,
                    }) => maintenance::Request::Expand {
                        request,
                        confirm: Some("cd".repeat(32).parse().unwrap()),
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
    let input = Form {
        world: "world".into(),
        ..Form::default()
    };
    let mut form = Maintenance {
        kind: Kind::Trim,
        ticks: "-1".into(),
        ..Maintenance::default()
    };
    assert!(form.request(&input).is_err());
    form.filtered = false;
    assert!(form.request(&input).is_ok());
}
