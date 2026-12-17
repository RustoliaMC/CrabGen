//! Contract of the fresh world command, without any Minecraft data.
use std::{fs, process::Command};

#[test]
fn no_implicit_seed_or_partial_coordinate_pair() {
    for extra in [
        &[][..],
        &["7", "--seed", "0"],
        &["--random-seed", "--seed", "1"],
        &["--seed", "2", "--seed", "3"],
        &["--seed", "2", "--threads", "0"],
        &["--seed", "2", "--nether", "128", "0"],
        &["--seed", "2", "--end", "128"],
        &["--seed", "2", "--depth", "16"],
        &["--seed", "2", "--shape", "star", "--depth", "32"],
        &["--seed", "2", "--nether-shape", "circle"],
        &["--seed", "2", "--end-depth", "24"],
        &["--seed", "2", "--shape", "ellipse", "--depth", "0"],
        &["--seed", "2", "--hardcore", "--cheats"],
        &["--seed", "2", "--hardcore", "--difficulty", "easy"],
        &["--seed", "2", "--border-warning", "5", "10"],
        &["--seed", "2", "--border", "NaN", "0", "0"],
        &[
            "--seed",
            "2",
            "--spawn",
            "0",
            "70",
            "0",
            "--spawn-at-center",
        ],
        &["--seed", "2", "--rule", "unknown_rule=true"],
        &[
            "--seed",
            "2",
            "--rule",
            "spawn_mobs=true",
            "--rule",
            "minecraft:spawn_mobs=false",
        ],
        &[
            "--seed", "2", "--nether", "32", "-16", "16", "--nether", "64", "0", "0",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
            .args(["create", "unused", "32", "--data", "missing"])
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{extra:?}");
        assert_eq!(output.stdout, b"");
    }
}

#[test]
fn refuses_existing_destination_and_reports_resolved_seed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("My 世界");
    fs::create_dir(&path).unwrap();
    fs::write(path.join("level.dat"), b"keep").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg("create")
        .arg(&path)
        .args([
            "512",
            "-32",
            "16",
            "--seed",
            "-9223372036854775808",
            "--data",
            "missing",
            "--nether",
            "32",
            "-12",
            "12",
            "--end",
            "64",
            "0",
            "-2048",
            "--no-structures",
            "--spawn-at-center",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("Seed -9223372036854775808"));
    assert!(error.contains("already exists"));
    assert_eq!(output.stdout, b"");
    assert_eq!(fs::read(path.join("level.dat")).unwrap(), b"keep");
}
