//! Existing-world settings use disposable roots and read-only source files.
use crabgen::{
    profile::{
        Dimension::{self, End, Nether, Overworld},
        JAVA_26_4, Preset, WorldSettings,
    },
    save::{
        GENERATION, LEVEL,
        fresh::{self, BORDERS, Difficulty, GAME_RULES, GameMode, Options, RuleValue, WorldBorder},
        inherit::{CLOCKS, Error, Settings, Spawn},
        session::Session,
    },
};
use crabgen_nbt::{Compound, Document, Limits, Tag, decode_gzip, encode_gzip};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir, tempdir_in};

fn write(root: &Path, relative: &str, doc: &Document) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, encode_gzip(doc, Limits::default()).unwrap()).unwrap();
}

fn edit(root: &Path, relative: &str, update: impl FnOnce(&mut Compound)) {
    let bytes = fs::read(root.join(relative)).unwrap();
    let mut doc = decode_gzip(&bytes, Limits::default()).unwrap();
    let key = if relative == LEVEL { "Data" } else { "data" };
    update(child(&mut doc.root, key));
    write(root, relative, &doc);
}

fn child<'a>(map: &'a mut Compound, key: &str) -> &'a mut Compound {
    let Some(Tag::Compound(data)) = map.get_mut(key) else {
        panic!("missing fixture key {key}")
    };
    data
}

fn document(fields: Compound) -> Document {
    Document {
        name: String::new(),
        root: Compound::from([
            ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
            ("data".into(), Tag::Compound(fields)),
        ]),
    }
}

fn clock(root: &Path, ticks: i64) {
    let state = Compound::from([
        ("total_ticks".into(), Tag::Long(ticks)),
        ("paused".into(), Tag::Byte(1)),
        ("partial_tick".into(), Tag::Float(0.75)),
        ("rate".into(), Tag::Float(2.0)),
    ]);
    write(
        root,
        CLOCKS,
        &document(Compound::from([
            ("minecraft:overworld".into(), Tag::Compound(state)),
            (
                "minecraft:the_end".into(),
                Tag::Compound(Compound::from([("total_ticks".into(), Tag::Long(0))])),
            ),
        ])),
    );
}

fn world(options: &Options) -> TempDir {
    let root = tempdir().unwrap();
    let settings = WorldSettings {
        preset: Preset::LargeBiomes,
        structures: false,
        ..WorldSettings::normal(-1_234_567_890)
    };
    let data = fresh::metadata_with_options(settings, "Keep me", [-12, 70, -3], options).unwrap();
    write(root.path(), LEVEL, &data.level);
    write(root.path(), GENERATION, &data.generation);
    for (relative, doc) in options.additional_files().unwrap() {
        write(root.path(), relative, &doc);
    }
    root
}

fn custom() -> Options {
    let mut options = Options {
        difficulty: Difficulty::Hard,
        cheats: true,
        mode: GameMode::Creative,
        bonus_chest: true,
        border: Some(
            WorldBorder::new([-8.5, 0.25], 160.5)
                .unwrap()
                .with_damage(0.5, 3.25)
                .unwrap()
                .with_warning(17, 480)
                .unwrap(),
        ),
        ..Options::default()
    };
    options.rules.set("spawn_mobs", "false").unwrap();
    options.rules.set("random_tick_speed", "0").unwrap();
    options
}

#[test]
fn read_only_preview_matches_a_locked_read_of_an_unopened_save() {
    let first = world(&Options::default());
    let copy = world(&Options::default());
    let root = first.path();
    let plan = Settings::preview(root, Overworld).unwrap();
    assert!(!root.join("session.lock").exists());
    assert_eq!(plan.dimension(), Overworld);
    assert_eq!(plan.options(), &Options::default());
    assert_eq!(plan.border(), WorldBorder::default());
    assert_eq!(plan.game_time(), 0);
    assert_eq!(plan.overworld_time(), 0);
    assert!(!plan.had_bonus_chest());
    assert_eq!(plan.world().preset, Preset::LargeBiomes);
    assert_eq!(plan.world().seed, -1_234_567_890);
    assert!(!plan.world().structures);
    let lock = Session::acquire(root).unwrap();
    plan.revalidate(&lock).unwrap();
    let live = Settings::read(&lock, Overworld).unwrap();
    assert_eq!(live.fingerprint(), plan.fingerprint());
    assert_ne!(
        live.fingerprint(),
        Settings::read(&lock, End).unwrap().fingerprint()
    );
    let other = Session::acquire(copy.path()).unwrap();
    assert_eq!(
        live.fingerprint(),
        Settings::read(&other, Overworld).unwrap().fingerprint()
    );
    assert!(matches!(live.revalidate(&other), Err(Error::Changed(_))));
}

#[test]
fn preserves_all_documents_and_skips_spawn_search_and_bonus_chest() {
    let mut options = custom();
    let temp = world(&options);
    let root = temp.path();
    edit(root, LEVEL, |data| {
        data.insert(
            "custom_note".into(),
            Tag::String("preserve unchanged".into()),
        );
        data.insert("Time".into(), Tag::Long(9_100_234));
        child(data, "difficulty_settings").insert("locked".into(), Tag::Byte(1));
        let spawn = child(data, "spawn");
        spawn.insert(
            "dimension".into(),
            Tag::String("minecraft:the_nether".into()),
        );
        spawn.insert("pos".into(), Tag::IntArray(vec![101, 42, -303]));
    });
    let docs = [
        LEVEL, GENERATION, GAME_RULES, BORDERS[0], BORDERS[1], BORDERS[2],
    ];
    let bytes = || docs.map(|name| fs::read(root.join(name)).unwrap());
    let before = bytes();
    let guard = Session::acquire(root).unwrap();
    let inherited = Settings::read(&guard, Overworld).unwrap();
    assert_eq!(
        inherited.spawn(),
        Spawn {
            dimension: Nether,
            position: [101, 42, -303]
        }
    );
    assert_eq!(inherited.game_time(), 9_100_234);
    assert_eq!(inherited.overworld_time(), 0);
    assert!(inherited.difficulty_locked());
    assert!(inherited.had_bonus_chest());
    options.bonus_chest = false;
    assert_eq!(inherited.options(), &options);
    assert_eq!(inherited.options().rules.iter().len(), 58);
    assert_eq!(
        inherited.options().rules.get("spawn_mobs"),
        Some(RuleValue::Bool(false))
    );
    inherited.require_initial_multiplier().unwrap();
    inherited.revalidate(&guard).unwrap();
    assert_eq!(bytes(), before);
}

#[test]
fn honors_only_the_selected_dimensions_border_without_coordinate_scaling() {
    let temp = world(&custom());
    let root = temp.path();
    edit(root, BORDERS[1], |data| {
        data.insert("center_x".into(), Tag::Double(201.375));
        data.insert("size".into(), Tag::Double(50.0));
        data.insert("lerp_target".into(), Tag::Double(50.0));
    });
    fs::remove_file(root.join(BORDERS[2])).unwrap();
    let guard = Session::acquire(root).unwrap();
    let original = Settings::read(&guard, Overworld).unwrap();
    let nether = Settings::read(&guard, Nether).unwrap();
    assert_eq!(
        nether.border(),
        WorldBorder::new([201.375, 0.25], 50.0)
            .unwrap()
            .with_damage(0.5, 3.25)
            .unwrap()
            .with_warning(17, 480)
            .unwrap()
    );
    assert_eq!(
        Settings::read(&guard, End).unwrap().border(),
        WorldBorder::default()
    );
    edit(root, BORDERS[1], |data| {
        data.insert("lerp_time".into(), Tag::Long(20));
    });
    original.revalidate(&guard).unwrap();
    let error = nether.revalidate(&guard).unwrap_err().to_string();
    assert!(
        error.contains(BORDERS[1]) && error.contains("lerp_time"),
        "{error}"
    );
}

#[test]
fn rechecks_missing_changed_and_replaced_extra_inputs() {
    let temp = world(&custom());
    let root = temp.path();
    let guard = Session::acquire(root).unwrap();
    let first = Settings::read(&guard, Overworld).unwrap();
    clock(root, 0);
    assert!(matches!(first.revalidate(&guard), Err(Error::Changed(_))));
    let present = Settings::read(&guard, Overworld).unwrap();
    assert_ne!(first.fingerprint(), present.fingerprint());
    let path = root.join(CLOCKS);
    let old = root.join("clock-old");
    fs::rename(&path, &old).unwrap();
    fs::copy(&old, &path).unwrap();
    let replaced = Settings::read(&guard, Overworld).unwrap();
    assert_eq!(present.fingerprint(), replaced.fingerprint());
    assert!(matches!(present.revalidate(&guard), Err(Error::Changed(_))));
    clock(root, 1);
    assert!(matches!(
        replaced.revalidate(&guard),
        Err(Error::Changed(_))
    ));
    let current = Settings::read(&guard, Overworld).unwrap();
    edit(root, GAME_RULES, |data| {
        data.insert("minecraft:spawn_mobs".into(), Tag::Byte(1));
    });
    assert!(matches!(current.revalidate(&guard), Err(Error::Changed(_))));
    let changed = Settings::read(&guard, Overworld).unwrap();
    fs::remove_file(root.join(BORDERS[0])).unwrap();
    assert!(matches!(changed.revalidate(&guard), Err(Error::Changed(_))));
}

#[test]
fn rejects_unsupported_or_ambiguous_inputs_with_the_offending_field() {
    for (file, key, value) in [
        (LEVEL, "initialized", Tag::Byte(0)),
        (LEVEL, "GameRules", Tag::Compound(Compound::new())),
        (LEVEL, "Time", Tag::Long(-2)),
        (LEVEL, "GameType", Tag::Int(4)),
        (GAME_RULES, "minecraft:spawn_mobs", Tag::Int(1)),
        (GAME_RULES, "minecraft:spawn_mobs", Tag::Byte(-1)),
        (GAME_RULES, "spawn_mobs", Tag::Byte(1)),
        (GAME_RULES, "minecraft:unknown", Tag::Byte(1)),
        (GAME_RULES, "minecraft:random_tick_speed", Tag::Int(-1)),
        (BORDERS[0], "size", Tag::Double(f64::NAN)),
        (BORDERS[0], "center_z", Tag::Double(-3.0e12)),
        (BORDERS[0], "warning_time", Tag::Int(-2)),
        (BORDERS[0], "lerp_time", Tag::Long(-1)),
        (CLOCKS, "not_a_vanilla_clock", Tag::Long(42)),
    ] {
        let temp = world(&custom());
        let root = temp.path();
        clock(root, 1);
        edit(root, file, |data| {
            data.insert(key.into(), value);
        });
        let error = Settings::preview(root, Overworld).unwrap_err().to_string();
        assert!(error.contains(file) && error.contains(key), "{error}");
        assert!(!root.join("session.lock").exists());
    }
}

#[test]
fn validates_compound_contents_and_auxiliary_data_versions() {
    let temp = world(&custom());
    let root = temp.path();
    edit(root, LEVEL, |data| {
        child(data, "difficulty_settings")
            .insert("difficulty".into(), Tag::String("custom".into()));
    });
    assert!(
        Settings::preview(root, Nether)
            .unwrap_err()
            .to_string()
            .contains("difficulty")
    );
    let second = world(&custom());
    let root = second.path();
    edit(root, LEVEL, |data| {
        child(data, "spawn").insert("pos".into(), Tag::IntArray(vec![0, 0]));
    });
    assert!(
        Settings::preview(root, End)
            .unwrap_err()
            .to_string()
            .contains("spawn.pos")
    );
    let third = world(&custom());
    let root = third.path();
    let mut doc = document(Compound::new());
    doc.root.insert("DataVersion".into(), Tag::Int(0));
    write(root, GAME_RULES, &doc);
    assert!(
        Settings::preview(root, End)
            .unwrap_err()
            .to_string()
            .contains("DataVersion")
    );
}

#[test]
fn refuses_aliased_or_unreadable_saved_settings() {
    let temp = world(&custom());
    let root = temp.path();
    fs::hard_link(root.join(GAME_RULES), root.join("another-name")).unwrap();
    let session = Session::acquire(root).unwrap();
    assert!(matches!(
        Settings::read(&session, End),
        Err(Error::Session(_))
    ));
    fs::remove_file(root.join("another-name")).unwrap();
    fs::write(root.join(GAME_RULES), b"not gzip").unwrap();
    assert!(matches!(
        Settings::read(&session, End),
        Err(Error::Metadata(_))
    ));
}

fn difficulty(root: &Path, dim: Dimension) -> u32 {
    let settings = Settings::preview(root, dim).unwrap();
    assert_eq!(settings.game_time(), 0);
    assert_eq!(
        settings.require_initial_multiplier().is_ok(),
        settings.local_multiplier().to_bits()
            == settings.options().difficulty.initial_multiplier().to_bits()
    );
    settings.local_multiplier().to_bits()
}

#[test]
fn clock_and_moon_phase_match_stock_difficulty_instance_bits() {
    let hard = world(&custom());
    let normal = world(&Options {
        difficulty: Difficulty::Normal,
        ..Options::default()
    });
    // Stock DifficultyInstance.getSpecialMultiplier, inhabited ticks zero.
    for (ticks, expected) in [
        (72_000, [0, 0x3e00_0000, 0, 0x3e00_0000]),
        (72_001, [0, 0x3e00_0020, 0, 0x3e00_0020]),
        (500_000, [0, 0x3e72_2220, 0, 0x3eb2_2220]),
        (
            960_000,
            [0x3d6e_ef00, 0x3f16_6668, 0x3d6e_ef00, 0x3f16_6668],
        ),
        (
            1_512_000,
            [0x3e40_0000, 0x3f48_0000, 0x3e80_0000, 0x3f60_0000],
        ),
        (1_632_000, [0, 0x3f00_0000, 0x3e80_0000, 0x3f60_0000]),
        (
            2_000_000,
            [0x3d80_0000, 0x3f18_0000, 0x3e80_0000, 0x3f60_0000],
        ),
        (
            i64::MAX,
            [0x3e00_0000, 0x3f30_0000, 0x3e80_0000, 0x3f60_0000],
        ),
    ] {
        clock(normal.path(), ticks);
        clock(hard.path(), ticks);
        let actual = [
            difficulty(normal.path(), Overworld),
            difficulty(hard.path(), Overworld),
            difficulty(normal.path(), Nether),
            difficulty(hard.path(), End),
        ];
        assert_eq!(actual, expected, "Overworld clock {ticks}");
    }
}

#[test]
#[ignore = "set CRABGEN_INHERIT_RUNS to local 26.4 pilot runs"]
fn frozen_vanilla_metadata_matches_all_three_dimensions_without_writing_source() {
    let runs = PathBuf::from(env::var_os("CRABGEN_INHERIT_RUNS").unwrap());
    let private = runs.join("inherit-dev");
    fs::create_dir_all(&private).unwrap();
    for (name, seed, spawn) in [
        ("pilot/02-frozen", 12345, [96, 146, -32]),
        ("pilot/03-frozen", 12345, [96, 146, -32]),
        ("zero-origin/01-frozen", 0, [-32, 70, 0]),
    ] {
        let source = runs.join(name).join("world");
        let temp = tempdir_in(&private).unwrap();
        for relative in [
            LEVEL, GENERATION, GAME_RULES, CLOCKS, BORDERS[0], BORDERS[1], BORDERS[2],
        ] {
            let path = temp.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::copy(source.join(relative), path).unwrap();
        }
        let session = Session::acquire(temp.path()).unwrap();
        for dimension in [Overworld, Nether, End] {
            let settings = Settings::read(&session, dimension).unwrap();
            assert_eq!(
                settings.spawn(),
                Spawn {
                    dimension: Overworld,
                    position: spawn
                }
            );
            assert_eq!(settings.world(), WorldSettings::normal(seed));
            assert_eq!(settings.options().difficulty, Difficulty::Easy);
            assert_eq!(settings.border(), WorldBorder::default());
            assert_eq!(settings.game_time(), 1);
            assert_eq!(settings.overworld_time(), 1);
            assert!(settings.options().rules.is_default());
            assert!(!settings.options().bonus_chest);
            settings.require_initial_multiplier().unwrap();
            settings.revalidate(&session).unwrap();
        }
    }
}
