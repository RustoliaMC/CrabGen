//! End-to-end previews, token checks and publication in disposable worlds.
use crabgen::{
    action::{
        Cancellation, Progress, Report, Request,
        maintenance::{self, Change, Mode, Stage},
        selection::{Adjustment, Anchor},
    },
    profile::{Dimension, WorldSettings},
    save::{self, fresh, maintenance::Side},
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, Region, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::{TempDir, tempdir};

fn command(root: &Path, verb: &str, options: &[&str], exit: i32) -> String {
    let response = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg(verb)
        .arg(root)
        .args(options)
        .output()
        .unwrap();
    let stdout = String::from_utf8(response.stdout).unwrap();
    let stderr = String::from_utf8(response.stderr).unwrap();
    assert_eq!(
        response.status.code(),
        Some(exit),
        "{verb} {options:?}\n{stdout}\n{stderr}"
    );
    if stdout.is_empty() { stderr } else { stdout }
}

fn region(root: &Path, x: i32) -> PathBuf {
    root.join(save::OVERWORLD)
        .join("region")
        .join(ChunkPos::new(x, 0).region().file_name())
}

fn occupied(root: &Path, x: i32) -> bool {
    Region::open(region(root, x))
        .unwrap()
        .entry(ChunkPos::new(x, 0))
        .unwrap()
        .is_some()
}

fn terrain(x: i32) -> Vec<u8> {
    let palette = |name: &str| {
        Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(TagType::String, vec![Tag::String(name.into())]),
        )]))
    };
    let sections = (-4..20)
        .map(|y| {
            Tag::Compound(Compound::from([
                ("Y".into(), Tag::Byte(y)),
                ("block_states".into(), palette("minecraft:air")),
                ("biomes".into(), palette("minecraft:plains")),
            ]))
        })
        .collect();
    let status = if x == 3 {
        "minecraft:terrain"
    } else {
        "minecraft:full"
    };
    let mut root = Compound::from([
        ("DataVersion".into(), Tag::Int(5136)),
        ("status".into(), Tag::String(status.into())),
        ("xPos".into(), Tag::Int(x)),
        ("zPos".into(), Tag::Int(0)),
        ("yPos".into(), Tag::Int(-4)),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ]);
    if x != 2 {
        root.insert(
            "InhabitedTime".into(),
            Tag::Long(match x {
                0 => 0,
                1 => 11,
                _ => 10,
            }),
        );
    }
    encode(
        &Document {
            name: String::new(),
            root,
        },
        Limits::default(),
    )
    .unwrap()
}

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let docs = fresh::metadata(WorldSettings::normal(-44), "Test", [8, 65, 8]).unwrap();
    for (name, document) in [
        (save::LEVEL, docs.level),
        (save::GENERATION, docs.generation),
    ] {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, encode_gzip(&document, Limits::default()).unwrap()).unwrap();
    }
    fs::create_dir_all(region(root, 0).parent().unwrap()).unwrap();
    for xs in [&[-1][..], &[0, 1, 2, 3]] {
        let mut file = RegionWriter::create(region(root, xs[0])).unwrap();
        for &x in xs {
            file.write(ChunkPos::new(x, 0), 42, Compression::Zlib, &terrain(x))
                .unwrap();
        }
        file.finish().unwrap();
    }
    temp
}

fn approval(text: &str) -> &str {
    let token = text
        .lines()
        .find_map(|s| s.strip_prefix("Approval token "))
        .unwrap();
    assert_eq!(token.len(), 64);
    token
}

#[test]
fn trim_requires_current_token_and_defaults_to_outside() {
    let temp = world();
    let root = temp.path();
    let mut options = vec!["--side", "1c", "--spawn", "--max-inhabited-time", "10"];
    let preview = command(root, "trim", &options, 0);
    assert!(
        preview.contains("OUTSIDE")
            && preview.contains("Full chunks to delete 1")
            && preview.contains("unknown time 1")
            && preview.contains("Partial chunks kept 1"),
        "{preview}"
    );
    assert!(preview.contains("Chunk Z 0    X -1"));
    let token = approval(&preview);
    options.extend(["--confirm", token, "--inside"]);
    assert!(command(root, "trim", &options, 1).contains("changed"));
    assert!(!root.join("session.lock").exists());
    assert!(occupied(root, -1));
    options.pop();
    assert!(command(root, "trim", &options, 0).contains("Maintenance complete"));
    assert!(!occupied(root, -1));
    for x in 0..4 {
        assert!(occupied(root, x));
    }
    assert!(command(root, "trim", &options, 1).contains("changed"));
}

#[test]
fn default_filter_is_zero_and_disabling_it_needs_separate_approval() {
    let temp = world();
    let root = temp.path();
    let base = [
        "--inside",
        "--shape",
        "rectangle",
        "--corners",
        "0",
        "0",
        "63",
        "15",
    ];
    let default = command(root, "trim", &base, 0);
    let mut explicit = base.to_vec();
    explicit.extend(["--max-inhabited-time", "0"]);
    assert_eq!(default, command(root, "trim", &explicit, 0));
    assert!(default.contains("Full chunks to delete 1") && default.contains("unknown time 1"));
    let mut broad = base.to_vec();
    broad.push("--all-inhabited");
    let wide = command(root, "trim", &broad, 0);
    assert!(wide.contains("Full chunks to delete 3") && wide.contains("No inhabited-time filter"));
    broad.extend(["--confirm", approval(&default)]);
    command(root, "trim", &broad, 1);
    assert!(!root.join("session.lock").exists());
    let mut apply = base.to_vec();
    apply.extend(["--confirm", approval(&default)]);
    command(root, "trim", &apply, 0);
    assert!(!occupied(root, 0));
    for x in 1..4 {
        assert!(occupied(root, x));
    }
}

#[test]
fn compact_is_paged_and_unknown_changes_invalidate_confirmation() {
    let temp = world();
    let root = temp.path();
    let before = fs::read(region(root, 0)).unwrap();
    let preview = command(root, "compact", &["--dry-run"], 0);
    let second = command(root, "compact", &["--page", "2"], 0);
    assert!(preview.contains("Group 1/2") && second.contains("Group 2/2"));
    assert!(second.contains("Chunk Z 0    X 0..=3"));
    assert_eq!(approval(&preview), approval(&second));
    assert_eq!(fs::read(region(root, 0)).unwrap(), before);
    assert!(command(root, "compact", &["--page", "3"], 2).contains("page"));
    let mut modified = before;
    modified[4099] ^= 1;
    fs::write(region(root, 0), &modified).unwrap();
    command(root, "compact", &["--confirm", approval(&preview)], 1);
    assert_eq!(fs::read(region(root, 0)).unwrap(), modified);
    assert!(!root.join("session.lock").exists());
    let current = command(root, "compact", &[], 0);
    let result = command(root, "compact", &["--confirm", approval(&current)], 0);
    assert!(result.contains("Committed 2 of 2 groups"));
    for x in -1..4 {
        assert!(occupied(root, x));
    }
}

#[test]
fn invalid_forms_never_write_and_idle_recovery_is_a_noop() {
    let temp = world();
    let root = temp.path();
    let digest = "0".repeat(64);
    for (verb, args) in [
        ("trim", &["--inside"][..]),
        ("trim", &["--side", "32", "--inside", "--outside"]),
        ("trim", &["--side", "32", "--max-inhabited-time", "-1"]),
        (
            "trim",
            &[
                "--side",
                "32",
                "--max-inhabited-time",
                "0",
                "--all-inhabited",
            ],
        ),
        ("trim", &["--border", "--confirm", "ff"]),
        ("compact", &["--dry-run", "--confirm", &digest]),
        ("compact", &["--confirm", &digest, "--page", "1"]),
        ("compact", &["--confirm", "--dry-run"]),
        ("compact", &["--page", "0"]),
        ("recover", &["--dry-run", "--confirm-recovery"]),
    ] {
        command(root, verb, args, 2);
    }
    command(root, "compact", &["--confirm", &digest], 1);
    assert!(command(root, "recover", &[], 0).contains("No pending"));
    assert!(command(root, "recover", &["--confirm-recovery"], 0).contains("No committed"));
    assert!(!root.join("session.lock").exists());
    assert!(!root.join(".crabgen-maintenance").exists());
}

#[test]
fn partial_cancellation_returns_committed_prefix_and_never_continues() {
    let temp = world();
    let root = temp.path();
    let selection =
        Selection::centered(Shape::Rectangle, [0, 8], Size::Dimensions([160, 16])).unwrap();
    let request = |mode| {
        Request::Maintenance(maintenance::Request::Edit {
            world: root.into(),
            dimension: Dimension::Overworld,
            mode,
            change: Change::Trim {
                anchor: Anchor::Area(selection),
                adjustment: Adjustment::None,
                side: Side::Inside,
                max_inhabited_time: None,
            },
        })
    };
    let stop = Cancellation::default();
    let Report::Maintenance(report) = request(Mode::Preview(NonZeroUsize::MIN))
        .run(&stop, |_| {})
        .unwrap()
    else {
        panic!("expected preview")
    };
    let maintenance::Report::Preview(first) = *report else {
        panic!("expected preview")
    };
    let Report::Maintenance(outcome) = request(Mode::Apply(first.token()))
        .run(&stop, |event| {
            if matches!(event, Progress::Maintenance(Stage::Committed(_))) {
                stop.cancel();
            }
        })
        .unwrap()
    else {
        panic!("expected publication report")
    };
    assert!(outcome.interrupted());
    assert!(outcome.to_string().contains("Committed 1 of 2"));
    assert!(!occupied(root, -1));
    assert!(occupied(root, 0));
    command(root, "recover", &["--confirm-recovery"], 0);
    assert!(occupied(root, 0));
}

#[test]
fn empty_dimension_needs_no_lock_or_approval() {
    let temp = world();
    let root = temp.path();
    let report = command(root, "compact", &["--dimension", "end"], 0);
    assert!(report.contains("Nothing to change"));
    assert!(!report.contains("Approval token"));
    assert!(!root.join("session.lock").exists());
}
