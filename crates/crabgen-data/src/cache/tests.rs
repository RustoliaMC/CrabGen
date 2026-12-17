//! Synthetic cache fixtures. No server data or runtimes are required.

use super::*;
use serde_json::json;
use tempfile::{TempDir, tempdir};

const TEMPLATE: &str = "data/minecraft/structure/test.nbt";
const DENSITY: &str = "data/minecraft/worldgen/density_function/test/depth.json";
const FORMULA: &[u8] = br#"{"value":0.8455124082255701}"#;

struct Fixture {
    root: TempDir,
    pin: String,
}

impl Fixture {
    fn new() -> Self {
        Self::for_version(VERSION, DATA_VERSION)
    }

    fn for_version(version: &str, data_version: i32) -> Self {
        let root = tempdir().unwrap();
        let template = [0x1f, 0x8b, 0xff];
        for (name, data) in [(DENSITY, FORMULA), (TEMPLATE, &template[..])] {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let t = digest(&template);
        let d = digest(FORMULA);
        let index = format!("{t}  {TEMPLATE}\n{d}  {DENSITY}\n");
        let manifest = json!({
            "schema": 1, "version": version, "data_version": data_version,
            "reports": false, "files": {TEMPLATE: t, DENSITY: d},
            "fingerprint": digest(index.as_bytes()),
        })
        .to_string();
        fs::write(root.path().join(MANIFEST), &manifest).unwrap();
        Self {
            root,
            pin: digest(manifest.as_bytes()),
        }
    }

    fn open(&self) -> Result<DataPack, Error> {
        load(
            self.root.path(),
            VERSION,
            &[Profile {
                version: VERSION,
                data_version: DATA_VERSION,
                manifest: &self.pin,
                reports: false,
            }],
        )
    }
}

#[test]
fn loads_binary_and_nested_json_and_survives_disk_changes() {
    let fixture = Fixture::new();
    let pack = fixture.open().unwrap();
    drop(fixture);
    assert!(!pack.has_reports());
    assert_eq!(pack.paths().collect::<Vec<_>>(), [TEMPLATE, DENSITY]);
    assert_eq!(pack.bytes(TEMPLATE).unwrap(), [0x1f, 0x8b, 0xff]);
    let node = pack
        .worldgen("density_function", "minecraft:test/depth")
        .unwrap();
    assert_eq!(
        node,
        pack.worldgen("density_function", "test/depth").unwrap()
    );
    let value = node["value"].as_f64().unwrap();
    assert_eq!(value.to_bits(), 0.845_512_408_225_570_1_f64.to_bits());
    assert!(matches!(pack.json(TEMPLATE), Err(Error::Json { .. })));
    assert!(matches!(
        pack.json("reports/blocks.json"),
        Err(Error::Missing(_))
    ));
}

#[test]
fn path_aliases_and_other_namespaces_are_rejected() {
    let pack = Fixture::new().open().unwrap();
    for bad in [
        "", "../data", "/data", "a\\b", "C:/data", "a//b", "a/./b", "a/../b", "data/",
    ] {
        assert!(
            matches!(pack.bytes(bad), Err(Error::InvalidPath(_))),
            "{bad:?}"
        );
    }
    for id in [
        "other:test/depth",
        "minecraft:",
        "minecraft:../test",
        ":test/depth",
    ] {
        assert!(matches!(
            pack.worldgen("density_function", id),
            Err(Error::InvalidPath(_))
        ));
    }
    assert!(matches!(
        pack.worldgen("density_function/test", "depth"),
        Err(Error::InvalidPath(_))
    ));
}

#[test]
fn a_locally_consistent_index_is_not_a_trusted_profile() {
    let fixture = Fixture::new();
    assert!(matches!(
        DataPack::open(fixture.root.path()),
        Err(Error::Manifest(_))
    ));
    fs::write(fixture.root.path().join(MANIFEST), b"{}").unwrap();
    assert!(matches!(fixture.open(), Err(Error::Manifest(_))));
}

#[test]
fn corrupted_missing_or_extra_member_prevents_opening() {
    let fixture = Fixture::new();
    let root = fixture.root.path();
    fs::write(root.join("extra.json"), b"{}").unwrap();
    assert!(matches!(fixture.open(), Err(Error::Unexpected(_))));
    fs::remove_file(root.join("extra.json")).unwrap();
    fs::write(root.join(DENSITY), b"{}").unwrap();
    assert!(matches!(fixture.open(), Err(Error::Integrity(name)) if name == DENSITY));
    fs::remove_file(root.join(DENSITY)).unwrap();
    assert!(matches!(fixture.open(), Err(Error::Integrity(name)) if name == DENSITY));
}

#[test]
fn bounds_file_size_before_parsing() {
    let fixture = Fixture::new();
    let root = fixture.root.path();
    for (name, limit) in [(TEMPLATE, MEMBER_LIMIT), (MANIFEST, MANIFEST_LIMIT)] {
        File::create(root.join(name))
            .unwrap()
            .set_len(limit + 1)
            .unwrap();
        assert!(matches!(fixture.open(), Err(Error::TooLarge(path)) if path == root.join(name)));
    }
}

#[cfg(unix)]
#[test]
fn directory_links_are_not_followed() {
    let fixture = Fixture::new();
    let root = fixture.root.path();
    let other = tempdir().unwrap();
    fs::rename(root.join("data"), other.path().join("data")).unwrap();
    std::os::unix::fs::symlink(other.path().join("data"), root.join("data")).unwrap();
    assert!(matches!(fixture.open(), Err(Error::Unexpected(_))));
}

#[test]
fn release_binding_checks_schema_data_version_and_pinned_identity() {
    let fixture = Fixture::for_version("26.3", 5023);
    let mut pins = [
        Profile {
            version: "26.3",
            data_version: 5023,
            manifest: &fixture.pin,
            reports: false,
        },
        Profile {
            version: VERSION,
            data_version: DATA_VERSION,
            manifest: "other",
            reports: false,
        },
    ];
    let root = fixture.root.path();
    let pack = load(root, "26.3", &pins).unwrap();
    assert_eq!(pack.version(), "26.3");
    assert_eq!(pack.data_version(), 5023);
    assert!(matches!(
        load(root, VERSION, &pins),
        Err(Error::VersionMismatch { found: "26.3", .. })
    ));
    pins[0].data_version = DATA_VERSION;
    assert!(matches!(load(root, "26.3", &pins), Err(Error::Manifest(_))));
    pins[0].data_version = 5023;
    pins[0].version = VERSION;
    assert!(matches!(
        load(root, VERSION, &pins),
        Err(Error::Manifest(_))
    ));
}

#[test]
fn unsupported_version_fails_before_touching_disk() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("absent");
    for version in ["", "26.2", "26.30", "26.4 ", "latest"] {
        assert!(
            matches!(DataPack::open_for(&missing,version),Err(Error::UnsupportedVersion(value)) if value==version)
        );
    }
}
