//! CLI contract checks for square coverage and world options.

use std::process::Command;

fn run(args: &[&str], code: i32) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(code), "{args:?} {result:?}");
    if code == 0 {
        assert_eq!(result.stderr, b"");
        String::from_utf8(result.stdout).unwrap()
    } else {
        assert_eq!(result.stdout, b"");
        String::from_utf8(result.stderr).unwrap()
    }
}

#[test]
fn unseeded_coverage_is_stable() {
    assert_eq!(
        run(&["plan", "16", "-1", "8"], 0),
        "16 × 16 blocks centered at (-1, 8)\nChunk X -1..=0    Chunk Z 0..=0\n2 chunks\n"
    );
}

#[test]
fn plans_seeded_world_in_dimension_coordinates() {
    let output = run(
        &[
            "plan",
            "512",
            "16384",
            "16384",
            "--seed",
            "0",
            "--game-version",
            "26.4",
            "--dimension",
            "nether",
            "--preset",
            "large_biomes",
            "--no-structures",
        ],
        0,
    );
    assert!(output.contains("Chunk X 1008..=1039    Chunk Z 1008..=1039\n1024 chunks\n"));
    assert!(output.contains("Java 26.4 (DataVersion 5136)\nSeed 0    Dimension nether\nOverworld preset large_biomes    Structures false"));
    assert!(run(&["plan", "1", "--seed", "🦀"], 0).contains("Seed 1772802 "));
    assert!(
        run(&["plan", "1", "--seed", "-9223372036854775808"], 0)
            .contains("Seed -9223372036854775808 ")
    );
}

#[test]
fn random_plan_can_be_replayed() {
    let random = run(&["plan", "512", "--random-seed"], 0);
    let seed = random
        .lines()
        .find_map(|line| line.strip_prefix("Seed "))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    assert_eq!(random, run(&["plan", "512", "--seed", seed], 0));
}

#[test]
fn rejects_ambiguous_and_unsupported_requests() {
    for args in [
        &["plan", "1", "2"][..],
        &["plan", "1", "--seed", "1", "--random-seed"],
        &["plan", "1", "--seed", "1", "--game-version", "26.3"],
        &["plan", "1", "--seed", "1", "--dimension", "custom"],
        &["plan", "1", "--seed", "1", "--preset", "custom"],
        &["plan", "1", "--no-structures"],
    ] {
        assert_ne!(run(args, 2), "");
    }
}
