use super::{nested, *};
use std::{collections::BTreeSet, env, path::PathBuf};

#[test]
fn default_options_preserve_legacy_metadata() {
    let settings = WorldSettings::normal(123);
    let options = Options::default();
    let old = metadata(settings, "Options", [1, 2, 3]).unwrap();
    let actual = metadata_with_options(settings, "Options", [1, 2, 3], &options).unwrap();
    assert_eq!(actual.level, old.level);
    assert_eq!(actual.generation, old.generation);
    assert_eq!(actual.settings, old.settings);
    assert_eq!(options.additional_files().unwrap(), []);
}

#[test]
fn mode_difficulty_and_hardcore_requirements() {
    let settings = WorldSettings::normal(123);
    for mode in GameMode::ALL {
        assert_eq!(mode.to_string().parse(), Ok(mode));
        for difficulty in Difficulty::ALL {
            assert_eq!(difficulty.to_string().parse(), Ok(difficulty));
            for hardcore in [false, true] {
                for cheats in [false, true] {
                    let opts = Options {
                        mode,
                        difficulty,
                        hardcore,
                        cheats,
                        ..Options::default()
                    };
                    let result = metadata_with_options(settings, "Settings", [0, 70, 0], &opts);
                    if hardcore
                        && (mode != GameMode::Survival || difficulty != Difficulty::Hard || cheats)
                    {
                        assert_eq!(result.unwrap_err(), Error::Hardcore);
                        assert_eq!(opts.additional_files().unwrap_err(), Error::Hardcore);
                        continue;
                    }
                    let world = result.unwrap();
                    let data = nested(&world.level.root, "Data");
                    let fields = nested(data, "difficulty_settings");
                    assert_eq!(data["GameType"], Tag::Int(mode.id()));
                    assert_eq!(data["allowCommands"], Tag::Byte(i8::from(cheats)));
                    assert_eq!(fields["difficulty"], text(&difficulty.to_string()));
                    assert_eq!(fields["hardcore"], Tag::Byte(i8::from(hardcore)));
                }
            }
        }
    }
    assert_eq!("builder".parse::<GameMode>(), Err(Error::GameMode));
    assert_eq!("extreme".parse::<Difficulty>(), Err(Error::Difficulty));
}

#[test]
fn bonus_chest_is_a_generation_flag_incompatible_with_hardcore() {
    let mut options = Options {
        bonus_chest: true,
        difficulty: Difficulty::Hard,
        ..Options::default()
    };
    let meta =
        metadata_with_options(WorldSettings::normal(1), "Bonus", [0, 70, 0], &options).unwrap();
    assert_eq!(
        nested(&meta.generation.root, "data")["bonus_chest"],
        Tag::Byte(1)
    );
    options.hardcore = true;
    assert_eq!(options.validate(), Err(Error::Hardcore));
}

#[test]
fn rule_overrides_are_typed_bounded_and_reversible() {
    let mut opts = Options::default();
    let rules = &mut opts.rules;
    let names = rules.iter().map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(names.len(), 58);
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    for (name, value) in rules.iter() {
        assert_eq!(rules.get(name), Some(value));
    }
    assert_eq!(
        rules.get("minecraft:keep_inventory"),
        Some(RuleValue::Bool(false))
    );
    assert_eq!(rules.get("spawn_mobs"), Some(RuleValue::Bool(true)));
    for (name, value) in [
        ("max_minecart_speed", "8"),
        ("mod:spawn_mobs", "false"),
        ("spawn_mobs", "0"),
        ("random_tick_speed", "true"),
        ("random_tick_speed", "2147483648"),
        ("max_snow_accumulation_height", "9"),
        ("max_block_modifications", "0"),
        ("fire_spread_radius_around_player", "-2"),
    ] {
        assert!(rules.set(name, value).is_err(), "{name}");
    }
    assert!(rules.set_value("spawn_mobs", RuleValue::Int(0)).is_err());
    assert!(rules.is_default());
    rules.set("minecraft:spawn_mobs", "false").unwrap();
    rules
        .set("minecraft:fire_spread_radius_around_player", "-1")
        .unwrap();
    assert!(rules.set("spawn_mobs", "not_boolean").is_err());
    assert_eq!(rules.get("spawn_mobs"), Some(RuleValue::Bool(false)));
    assert_eq!(rules.overrides().len(), 2);
    let docs = opts.additional_files().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].0, GAME_RULES);
    let fields = nested(&docs[0].1.root, "data");
    assert_eq!(fields.len(), 58);
    assert_eq!(fields["minecraft:spawn_mobs"], Tag::Byte(0));
    assert_eq!(
        fields["minecraft:fire_spread_radius_around_player"],
        Tag::Int(-1)
    );
    opts.rules.set("spawn_mobs", "true").unwrap();
    opts.rules
        .set_value("fire_spread_radius_around_player", RuleValue::Int(128))
        .unwrap();
    assert_eq!(opts, Options::default());
}

#[test]
fn border_dimensions_and_half_open_block_bounds() {
    let border = WorldBorder::new([-0.0, 4.5], 9.0)
        .unwrap()
        .with_damage(1.25, 2.5)
        .unwrap()
        .with_warning(7, 180)
        .unwrap();
    assert_eq!(border.center()[0].to_bits(), 0);
    for p in [[-4, 0], [4, 8]] {
        assert!(border.contains(p));
    }
    for p in [[-5, 0], [5, 8], [0, 9], [0, -1]] {
        assert!(!border.contains(p));
    }
    assert!(
        !WorldBorder::new([29_999_984.0, 0.0], 20.0)
            .unwrap()
            .contains([29_999_984, 0])
    );
    let options = Options {
        border: Some(border),
        ..Options::default()
    };
    let docs = options.additional_files().unwrap();
    assert_eq!(docs.len(), 3);
    for ((path, doc), expected) in docs.iter().zip(BORDERS) {
        assert_eq!(*path, expected);
        assert_eq!(doc.root["DataVersion"], Tag::Int(5136));
        let data = nested(&doc.root, "data");
        assert_eq!(data["center_z"], Tag::Double(4.5));
        assert_eq!(data["size"], Tag::Double(9.0));
        assert_eq!(data["lerp_target"], data["size"]);
        assert_eq!(data["lerp_time"], Tag::Long(0));
        assert_eq!(data["warning_time"], Tag::Int(180));
        assert_eq!(data["warning_blocks"], Tag::Int(7));
        assert_eq!(data["damage_per_block"], Tag::Double(1.25));
        assert_eq!(data["safe_zone"], Tag::Double(2.5));
    }
    assert_eq!(
        metadata_with_options(WorldSettings::normal(1), "Border", [0, 65, 9], &options)
            .unwrap_err(),
        Error::OutsideBorder([0, 65, 9])
    );
}

#[test]
fn malformed_borders_never_reach_the_codec() {
    let border = WorldBorder::default();
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(WorldBorder::new([v, 0.0], 1.0).is_err());
        assert!(WorldBorder::new([0.0; 2], v).is_err());
        assert!(border.with_damage(0.2, v).is_err());
    }
    assert!(WorldBorder::new([0.0, 29_999_985.0], 100.0).is_err());
    assert!(WorldBorder::new([0.0; 2], 59_999_969.0).is_err());
    assert!(WorldBorder::new([0.0; 2], 0.0).is_err());
    assert!(border.with_warning(-1, 5).is_err());
    assert!(border.with_damage(-1.0, 5.0).is_err());
}

#[test]
#[ignore = "requires the local stock 26.4 pilot"]
fn default_side_documents_match_stock() {
    let world = crate::test_runs().join("pilot/02-frozen/world");
    let read = |name: &str| {
        crabgen_nbt::decode_gzip(&fs::read(world.join(name)).unwrap(), Limits::default()).unwrap()
    };
    let rules = read(GAME_RULES);
    assert_eq!(nested(&rules.root, "data"), &GameRules::default().data());
    for name in BORDERS {
        let doc = read(name);
        assert_eq!(nested(&doc.root, "data"), &WorldBorder::default().data());
    }
}

#[test]
#[ignore = "requires CRABGEN_FRESH_VECTORS from FreshVectors"]
fn stock_settings_and_rule_contracts() {
    let input = fs::read_to_string(env::var_os("CRABGEN_FRESH_VECTORS").unwrap()).unwrap();
    let defaults = GameRules::default();
    let mut keys = BTreeSet::new();
    let mut modes = BTreeSet::new();
    let mut levels = BTreeSet::new();
    for line in input.lines() {
        let row: Vec<_> = line.split_whitespace().collect();
        match row.as_slice() {
            ["mode", key, id] => {
                assert_eq!(
                    key.parse::<GameMode>().unwrap().id(),
                    id.parse::<i32>().unwrap()
                );
                modes.insert(*key);
            }
            ["difficulty", key, value] => {
                let got = key.parse::<Difficulty>().unwrap().initial_multiplier();
                assert_eq!(got.to_bits(), value.parse::<f32>().unwrap().to_bits());
                levels.insert(*key);
            }
            ["rule", key, value] => {
                assert_eq!(
                    defaults.get(key),
                    Some(RuleValue::Bool(value.parse().unwrap()))
                );
                keys.insert(*key);
            }
            ["rule", key, value, min, max] => {
                assert_eq!(
                    defaults.get(key),
                    Some(RuleValue::Int(value.parse().unwrap()))
                );
                let mut rules = defaults.clone();
                rules.set(key, min).unwrap();
                rules.set(key, max).unwrap();
                for outside in [
                    min.parse::<i64>().unwrap() - 1,
                    max.parse::<i64>().unwrap() + 1,
                ] {
                    assert!(rules.set(key, &outside.to_string()).is_err());
                }
                keys.insert(*key);
            }
            _ => panic!("unexpected stock row {line}"),
        }
    }
    assert_eq!(keys.len(), defaults.iter().len());
    assert_eq!(modes.len(), GameMode::ALL.len());
    assert_eq!(levels.len(), Difficulty::ALL.len());
}

#[test]
#[ignore = "writes two new disposable saves for test/vanilla/fresh_options.py"]
fn prepare_fresh_option_trials() {
    let root = PathBuf::from(env::var_os("CRABGEN_FRESH_TRIALS").unwrap());
    fs::create_dir(&root).unwrap();
    for hardcore in [false, true] {
        let key = if hardcore { "hardcore" } else { "creative" };
        let folder = root.join(key).join("world");
        let mut options = Options {
            mode: if hardcore {
                GameMode::Survival
            } else {
                GameMode::Creative
            },
            difficulty: if hardcore {
                Difficulty::Hard
            } else {
                Difficulty::Normal
            },
            hardcore,
            cheats: !hardcore,
            border: Some(
                WorldBorder::new([-5.5, 12.25], 256.0)
                    .unwrap()
                    .with_damage(0.5, 7.25)
                    .unwrap()
                    .with_warning(11, 440)
                    .unwrap(),
            ),
            ..Options::default()
        };
        options.rules.set("keep_inventory", "true").unwrap();
        options.rules.set("spawn_mobs", "false").unwrap();
        options.rules.set("random_tick_speed", "0").unwrap();
        options
            .rules
            .set("max_snow_accumulation_height", "8")
            .unwrap();
        let meta =
            metadata_with_options(WorldSettings::normal(12345), key, [96, 146, -32], &options)
                .unwrap();
        let mut documents = options.additional_files().unwrap();
        documents.extend([(GENERATION, meta.generation), (LEVEL, meta.level)]);
        for (path, doc) in documents {
            let dest = folder.join(path);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(dest, encode_gzip(&doc, Limits::default()).unwrap()).unwrap();
        }
    }
}
