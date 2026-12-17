//! Opt-in checks using only the user's locally prepared inputs.

#![cfg(test)]

use crabgen_data::{DataPack, Error};
use std::path::Path;

fn check(version: &str, reports: bool, fingerprint: &str) {
    let (data_version, raw_count, block_count) = match version {
        "26.3" => (5023, 3174, 1286),
        "26.4" => (5136, 3252, 1311),
        other => panic!("unexpected release {other}"),
    };
    let path = Path::new("../../test/runs/data-dev").join(if reports {
        version.to_owned()
    } else {
        format!("{version}-raw")
    });
    let profile = DataPack::open_for(&path, version).unwrap();
    assert_eq!(profile.version(), version);
    assert_eq!(profile.data_version(), data_version);
    let wrong = if version == "26.3" {
        DataPack::open(&path)
    } else {
        DataPack::open_for(&path, "26.3")
    };
    assert!(matches!(wrong,Err(Error::VersionMismatch {found,..}) if found==version));
    assert_eq!(profile.has_reports(), reports);
    assert_eq!(profile.fingerprint(), fingerprint);
    assert_eq!(
        profile.paths().len(),
        raw_count + if reports { 4 } else { 0 }
    );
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
        assert_eq!(blocks.unwrap().as_object().unwrap().len(), block_count);
    } else {
        assert!(matches!(blocks, Err(Error::Missing(_))));
    }
}

#[test]
#[ignore = "requires test/runs/data-dev/26.4-raw"]
fn embedded_data() {
    check(
        "26.4",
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

#[test]
#[ignore = "requires test/runs/data-dev/26.3-raw"]
fn embedded_data_26_3() {
    check(
        "26.3",
        false,
        "3f88efe775328609e86d50c5cd2c840653e7293434dfa394dc963a6ae0eb345f",
    );
}

#[test]
#[ignore = "requires test/runs/data-dev/26.3 with reports"]
fn data_with_reports_26_3() {
    check(
        "26.3",
        true,
        "22e75a6a22bf1361e3cc95e813f28e01bdf563c9f36aacd90eabc5899f42ef8b",
    );
}
