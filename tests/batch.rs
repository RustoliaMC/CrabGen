//! Batch syntax and all-input preflight, independent of the private cache.

use std::process::Command;

fn reject(args: &[&str], exit: i32, expected: &str) {
    let root = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .current_dir(root.path())
        .arg("batch")
        .args(args)
        .output()
        .unwrap();
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(exit), "{diagnostic}");
    assert!(diagnostic.contains(expected), "{diagnostic}");
    assert_eq!(output.stdout, b"");
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[test]
fn only_nonempty_create_commands_are_accepted() {
    reject(&["--jobs", "0", "--", "create"], 2, "invalid value");
    reject(&["--", "batch", "--", "create"], 2, "begin with create");
    reject(&["--", "versions"], 2, "begin with create");
    reject(&["--", "--next"], 2, "begin with create");
    reject(
        &[
            "--", "create", "one", "16", "--seed", "0", "--data", "cache", "--next",
        ],
        2,
        "begin with create",
    );
}

#[test]
fn validate_every_destination_and_reservation_before_opening_the_cache() {
    let mut args = vec![
        "--", "create", "one", "16", "--seed", "0", "--data", "cache", "--next", "create", "./one",
        "32", "--seed", "42", "--data", "cache",
    ];
    reject(&args, 1, "Duplicate world destination");
    args[10] = "two";
    reject(&args, 1, "World 1:");
    args.splice(0..0, ["--memory-mib", "100"]);
    reject(&args, 1, "exceeding");
}

#[cfg(windows)]
#[test]
fn reject_case_aliases_before_writing() {
    reject(
        &[
            "--", "create", "one", "16", "--seed", "0", "--data", "cache", "--next", "create",
            "ONE", "16", "--seed", "0", "--data", "cache",
        ],
        1,
        "Duplicate world destination",
    );
}
