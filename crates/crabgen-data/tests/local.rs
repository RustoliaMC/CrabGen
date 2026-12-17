//! Opt-in checks using only the user's locally prepared 26.4 inputs.

#![cfg(test)]

use crabgen_data::{DataPack, Error};
use std::path::Path;

fn check(mode: &str, reports: bool, fingerprint: &str) {
    let path = Path::new("../../test/runs/data-dev").join(mode);
    let profile = DataPack::open(path).unwrap();
    assert_eq!(profile.has_reports(), reports);
    assert_eq!(profile.fingerprint(), fingerprint);
    assert_eq!(profile.paths().len(), if reports { 3256 } else { 3252 });
    let mut templates = 0;
    for name in profile.paths() {
        let extension = Path::new(name).extension().unwrap();
        if extension == "json" {
            profile.json(name).unwrap();
        } else {
            assert_eq!(extension, "nbt");
            assert!(profile.bytes(name).unwrap().starts_with(&[0x1f, 0x8b]));
            templates += 1;
        }
    }
    assert_eq!(templates, 1511);
    assert!(profile.worldgen("noise_settings", "overworld").unwrap()["noise_router"].is_object());
    assert!(
        profile
            .worldgen("density_function", "minecraft:overworld/depth")
            .unwrap()
            .is_object()
    );
    assert!(
        profile
            .worldgen("noise", "minecraft:nether/temperature")
            .unwrap()
            .is_object()
    );

    let blocks = profile.json("reports/blocks.json");
    if reports {
        assert_eq!(blocks.unwrap().as_object().unwrap().len(), 1311);
    } else {
        assert!(matches!(blocks, Err(Error::Missing(_))));
    }
}

#[test]
#[ignore = "requires test/runs/data-dev/26.4-raw"]
fn embedded_data() {
    check(
        "26.4-raw",
        false,
        "f67eb09003086a3424afbd8d3b81ad59ee421ed75966bb5dc490f6eb9fb452d2",
    );
}

#[test]
#[ignore = "requires test/runs/data-dev/26.4 with reports"]
fn data_with_reports() {
    check(
        "26.4",
        true,
        "a41299878a6af2d6d317f3e60d7745614c1e01392598f35b8310f079abdaaf9f",
    );
}
