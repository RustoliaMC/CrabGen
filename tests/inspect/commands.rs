//! Exercise the public inspection command against disposable fixtures.
use super::{DIM, STOPPED, encoded, file, store, terrain, world};
use crabgen::{
    action::{
        Cancellation, Error, Progress, Request,
        inspection::{self, Scope},
    },
    save::Store,
};
use crabgen_nbt::Tag;
use std::{path::Path, process::Command};

fn inspect(root: &Path, options: &[&str], exit: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg("inspect")
        .arg(root)
        .args(options)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{options:?}\n{stdout}\n{stderr}"
    );
    if stdout.is_empty() { stderr } else { stdout }
}

#[test]
fn plain_metadata_stays_cheap_and_inventory_diagnoses_damage() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    file(&folder, &[(-1, b"indecodable".to_vec())]);
    let metadata = inspect(root, &[], 0);
    assert_eq!(
        metadata.trim(),
        "Java 26.4 (DataVersion 5136)\nSeed 23    Overworld preset normal    Structures true"
    );
    let all = inspect(root, &["--inventory"], 1);
    for expected in [
        "Overworld",
        "Nether",
        "End",
        "Corrupt 1",
        "region/r.-1.0.mca",
        "chunk (-1, 0)",
        "No files changed",
    ] {
        assert!(all.contains(expected), "{expected}\n{all}");
    }
    let single = inspect(root, &["--inventory", "--dimension", "end"], 0);
    assert!(!single.contains("Nether"));
    assert!(single.contains("Stores    none"));
    assert!(!root.join(STOPPED).exists());
}

#[test]
fn selected_region_ranges_and_stages_are_bounded_separately() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    let mut partial = terrain(-1, DIM);
    partial.insert("status".into(), Tag::String("minecraft:terrain".into()));
    file(
        &folder,
        &[(-1, encoded(partial)), (-2, encoded(terrain(-2, DIM)))],
    );
    let report = inspect(root, &["--scan", "--region", "-1", "0", "--limit", "2"], 0);
    for expected in [
        "Chunk X -32..=-1",
        "Chunk Z 0..=31",
        "Requested 1024",
        "Missing 1022",
        "Full 1",
        "Partial 1",
        "minecraft:terrain",
        "chunk X -32..=-3  Z 0",
        "chunk X -32..=-1  Z 1",
    ] {
        assert!(report.contains(expected), "{expected}\n{report}");
    }
    assert_eq!(report.matches("vacant slots").count(), 2);
    let quiet = inspect(root, &["--scan", "--region", "-1", "0", "--limit", "0"], 0);
    assert!(!quiet.contains("(sample)"));
    assert!(quiet.contains("Missing 1022"));
}

#[test]
fn saved_anchor_selection_and_explicit_selection_match() {
    let temp = world();
    let root = temp.path();
    let anchored = inspect(
        root,
        &[
            "--scan", "--shape", "ellipse", "--spawn", "--radii", "2c", "1c", "--expand", "5",
        ],
        0,
    );
    let resolved = inspect(
        root,
        &[
            "--scan", "--shape", "ellipse", "--center", "-1", "7", "--width", "74", "--depth", "42",
        ],
        0,
    );
    assert_eq!(anchored, resolved);
    let border = inspect(
        root,
        &[
            "--scan",
            "--dimension",
            "nether",
            "--border",
            "--limit",
            "1",
        ],
        0,
    );
    assert!(border.contains("Nether"));
    assert_eq!(border.matches("no region file").count(), 1);
    assert!(!root.join(STOPPED).exists());
}

#[test]
fn ambiguous_requests_fail_before_looking_at_the_world() {
    let missing = Path::new("nonexistent-inspect-test");
    for args in [
        &["--scan"][..],
        &["--dimension", "nether"],
        &["--inventory", "--limit", "65"],
        &["--scan", "--inventory", "--side", "32"],
        &["--scan", "--region", "0", "0", "--expand", "8"],
        &["--scan", "--region", "0", "1", "--side", "32"],
        &["--scan", "--region", "2147483647", "0"],
        &["--scan", "--width", "1c"],
        &["--scan", "--border", "--center", "0", "0"],
        &["--inventory", "--spawn"],
        &["--shape", "star", "--radius", "1k"],
        &["--region", "1", "2"],
    ] {
        assert_ne!(inspect(missing, args, 2), "");
    }
}

#[test]
fn cancel_at_first_file_boundary() {
    let temp = world();
    let root = temp.path();
    let folder = store(root, DIM, Store::Terrain);
    file(&folder, &[(-1, encoded(terrain(-1, DIM)))]);
    let stop = Cancellation::default();
    let result = Request::Inspection(inspection::Request {
        world: root.into(),
        scope: Scope::Inventory(None),
        limit: 0,
    })
    .run(&stop, |p| {
        if matches!(p, Progress::Inspection { regions: 1, .. }) {
            stop.cancel();
        }
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(!root.join(STOPPED).exists());
}
