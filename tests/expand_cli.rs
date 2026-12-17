//! CLI and typed expansion exercise only disposable save metadata.
use crabgen::{
    action::{
        self, Cancellation, Progress, Report, Request,
        maintenance::{self, Expansion, Stage},
        selection::{Adjustment, Anchor},
    },
    profile::{Dimension, WorldSettings},
    save::{self, fresh},
    selection::{Shape, Size},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode, encode_gzip};
use std::{fs, num::NonZeroUsize, path::Path, process::Command};
use tempfile::{TempDir, tempdir};

fn run(root: &Path, verb: &str, args: &[&str], code: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_crabgen"))
        .arg(verb)
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{verb} {args:?}\n{text}\n{diagnostic}"
    );
    if text.is_empty() { diagnostic } else { text }
}

fn world() -> TempDir {
    let temp = tempdir().unwrap();
    let options = fresh::Options {
        bonus_chest: true,
        border: Some(fresh::WorldBorder::new([8.0, 8.0], 96.0).unwrap()),
        ..fresh::Options::default()
    };
    let meta =
        fresh::metadata_with_options(WorldSettings::normal(-441), "Test", [8, 65, 8], &options)
            .unwrap();
    let primary = [
        (save::LEVEL, meta.level),
        (save::GENERATION, meta.generation),
    ];
    for (name, document) in primary
        .into_iter()
        .chain(options.additional_files().unwrap())
    {
        let file = temp.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, encode_gzip(&document, Limits::default()).unwrap()).unwrap();
    }
    temp
}

fn record(x: i32, status: &str) -> Vec<u8> {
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
    let root = Compound::from([
        ("DataVersion".into(), Tag::Int(5136)),
        ("xPos".into(), Tag::Int(x)),
        ("yPos".into(), Tag::Int(-4)),
        ("zPos".into(), Tag::Int(0)),
        ("status".into(), Tag::String(status.into())),
        ("sections".into(), Tag::List(TagType::Compound, sections)),
    ]);
    encode(
        &Document {
            name: String::new(),
            root,
        },
        Limits::default(),
    )
    .unwrap()
}

fn approval(text: &str) -> &str {
    let token = text
        .lines()
        .find_map(|line| line.strip_prefix("Approval token "))
        .unwrap();
    assert_eq!(token.len(), 64);
    assert!(token.as_bytes().iter().all(u8::is_ascii_hexdigit));
    token
}

fn preview(root: &Path) -> Request {
    Request::Maintenance(maintenance::Request::Expand {
        request: Expansion {
            world: root.into(),
            data: "missing-cache".into(),
            threads: NonZeroUsize::MIN,
            dimension: Dimension::Overworld,
            anchor: Anchor::Spawn {
                shape: Shape::Square,
                size: Size::Side(16),
            },
            adjustment: Adjustment::None,
        },
        confirm: None,
    })
}

#[test]
fn preview_matches_the_typed_request_and_checks_approval_before_locking() {
    let temp = world();
    let root = temp.path();
    let args = [
        "--side",
        "1c",
        "--spawn",
        "--data",
        "missing-cache",
        "--threads",
        "1",
    ];
    let text = run(root, "expand", &args, 0);
    assert!(
        text.contains("Back up") && text.contains("seams") && text.contains("Support"),
        "{text}"
    );
    assert!(text.contains("16 × 16 blocks centered at (8, 8)") && text.contains("-441"));
    let token = approval(&text);
    let report = preview(root).run(&Cancellation::default(), |_| {}).unwrap();
    assert_eq!(report.to_string(), text.trim_end());
    let Report::Maintenance(report) = report else {
        panic!("expected preview")
    };
    let maintenance::Report::ExpansionPreview(preview) = *report else {
        panic!("expected expansion")
    };
    assert_eq!(preview.plan.targets.missing, 1);
    assert!(preview.plan.support.missing > 0);
    assert_eq!(preview.token().unwrap().to_string(), token);
    let mut explicit = args.to_vec();
    explicit.push("--dry-run");
    assert_eq!(text, run(root, "expand", &explicit, 0));
    for (index, replacement) in [(1, "2c"), (4, "different-cache"), (6, "2")] {
        let mut changed = args.to_vec();
        changed[index] = replacement;
        changed.extend(["--confirm", token]);
        assert!(run(root, "expand", &changed, 1).contains("changed"));
    }
    assert!(!root.join("session.lock").exists());
    assert!(!root.join(".crabgen-expansion").exists());
}

#[test]
fn native_shapes_and_stopped_anchors_resolve_without_a_cache() {
    let temp = world();
    let root = temp.path();
    for (options, expected) in [
        (
            &[
                "--shape", "circle", "--radius", "1c", "--center", "-8", "-24",
            ][..],
            "32 × 32 blocks centered at (-8, -24)",
        ),
        (
            &["--shape", "ellipse", "--radii", "2c", "1c", "--spawn"],
            "64 × 32 blocks centered at (8, 8)",
        ),
        (
            &["--shape", "rectangle", "--corners", "-16", "0", "15", "15"],
            "32 × 16 blocks centered at (0, 8)",
        ),
        (
            &["--border", "--contract", "1c", "--dimension", "nether"],
            "64 × 64 blocks centered at (8, 8)",
        ),
        (
            &["--side", "16", "--expand", "8", "--dimension", "end"],
            "32 × 32 blocks centered at (0, 0)",
        ),
    ] {
        let mut args = vec!["--data", "missing-cache"];
        args.extend(options);
        let text = run(root, "expand", &args, 0);
        assert!(text.contains(expected), "{text}");
        approval(&text);
    }
    run(
        root,
        "expand",
        &[
            "--side",
            "16",
            "--dimension",
            "end",
            "--spawn",
            "--data",
            "cache",
        ],
        1,
    );
    assert!(!root.join("session.lock").exists());
}

#[test]
fn full_targets_are_skipped_and_earlier_stages_reported() {
    let temp = world();
    let root = temp.path();
    let folder = root.join(save::OVERWORLD).join("region");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("r.0.0.mca");
    let mut writer = RegionWriter::create(&path).unwrap();
    for (x, name) in [(0, "minecraft:full"), (1, "minecraft:terrain")] {
        writer
            .write(ChunkPos::new(x, 0), 72, Compression::Zlib, &record(x, name))
            .unwrap();
    }
    writer.finish().unwrap();
    let before = fs::read(&path).unwrap();
    let text = run(
        root,
        "expand",
        &["--data", "cache", "--side", "16", "--spawn"],
        0,
    );
    assert!(
        text.contains("Nothing to change") && !text.contains("Approval token"),
        "{text}"
    );
    let scope = run(
        root,
        "expand",
        &[
            "--data",
            "cache",
            "--shape",
            "rectangle",
            "--corners",
            "0",
            "0",
            "47",
            "15",
        ],
        0,
    );
    assert!(
        scope.contains("1 full    1 partial    1 missing"),
        "{scope}"
    );
    approval(&scope);
    assert_eq!(fs::read(path).unwrap(), before);
    assert!(!root.join("session.lock").exists());
}

#[test]
fn rejects_unconfirmed_or_incompatible_changes_and_supports_cancellation() {
    let temp = world();
    let root = temp.path();
    let digest = "dd".repeat(32);
    for args in [
        &["--side", "16"][..],
        &["--data", "cache"],
        &["--data", "cache", "--side", "1c", "--radius", "2"],
        &["--data", "cache", "--side", "16", "--seed", "123"],
        &["--data", "cache", "--side", "16", "--no-structures"],
        &["--data", "cache", "--side", "16", "--overwrite"],
        &["--data", "cache", "--side", "16", "--threads", "0"],
        &["--data", "cache", "--side", "16", "--confirm", "123"],
        &[
            "--data",
            "cache",
            "--side",
            "16",
            "--confirm",
            &digest,
            "--dry-run",
        ],
    ] {
        run(root, "expand", args, 2);
    }
    let stop = Cancellation::default();
    let outcome = preview(root).run(&stop, |p| {
        if matches!(p, Progress::Maintenance(Stage::Preview)) {
            stop.cancel();
        }
    });
    assert!(matches!(outcome, Err(action::Error::Cancelled)));
    assert!(!root.join("session.lock").exists());
}

#[test]
fn recovery_only_resolves_the_reviewed_checkpoint_and_rejects_conflicts() {
    let temp = world();
    let root = temp.path();
    let dir = root.join(".crabgen-expansion");
    fs::create_dir(&dir).unwrap();
    let draft = dir.join("draft");
    fs::write(&draft, []).unwrap();
    let status = run(root, "recover", &[], 0);
    assert!(status.contains("Pending expansion"), "{status}");
    assert!(draft.exists());
    run(root, "expand", &["--side", "16", "--data", "cache"], 1);
    assert!(!root.join("session.lock").exists());
    let maintenance = root.join(".crabgen-maintenance");
    fs::create_dir(&maintenance).unwrap();
    fs::write(maintenance.join("draft"), []).unwrap();
    run(root, "recover", &["--confirm-recovery"], 1);
    assert!(draft.exists());
    assert!(maintenance.join("draft").exists());
    fs::remove_file(maintenance.join("draft")).unwrap();
    let result = run(root, "recover", &["--confirm-recovery"], 0);
    assert!(result.contains("Expansion recovery"), "{result}");
    assert!(!draft.exists());
    assert!(run(root, "recover", &[], 0).contains("No pending"));
    assert!(!root.join(save::OVERWORLD).join("region").exists());
}

#[test]
fn confirmed_job_rejects_a_missing_cache_without_publishing() {
    let temp = world();
    let root = temp.path();
    let before = [save::LEVEL, save::GENERATION].map(|path| fs::read(root.join(path)).unwrap());
    let data = root.join("absent-cache");
    let mut args = vec!["--side", "1c", "--spawn", "--data", data.to_str().unwrap()];
    let text = run(root, "expand", &args, 0);
    args.extend(["--confirm", approval(&text)]);
    let diagnostic = run(root, "expand", &args, 1);
    assert!(
        diagnostic.contains("backup") && diagnostic.contains("absent-cache"),
        "{diagnostic}"
    );
    assert_eq!(
        [save::LEVEL, save::GENERATION].map(|path| fs::read(root.join(path)).unwrap()),
        before
    );
    assert!(!root.join(save::OVERWORLD).join("region").exists());
    assert!(!root.join(".crabgen-expansion").exists());
}

#[test]
fn interrupted_expansion_keeps_committed_counts() {
    let stage = Stage::Expanding(crabgen::expand::Progress::Committed(1, 2));
    assert_eq!(stage.counts(), Some((1, 2)));
    let report = maintenance::Report::Expanded(crabgen::expand::Report {
        groups: 1,
        total: 2,
        saved: 4,
        skipped: 3,
        support: 7,
    });
    assert!(report.interrupted());
    assert!(report.to_string().contains("1 of 2"));
}
