use super::*;
use std::fs;

fn square(side: u32, center: [i32; 2]) -> Selection {
    Selection::centered(
        crate::selection::Shape::Square,
        center,
        crate::selection::Size::Side(side),
    )
    .unwrap()
}

fn request(root: &Path) -> Request {
    Request {
        world: root.join("New 🦀 world"),
        name: "New 🦀 world".into(),
        data: root.join("missing-cache"),
        area: square(64, [0, 0]),
        seed: 0,
        preset: Preset::Normal,
        nether: None,
        end: None,
        structures: true,
        spawn: Spawn::Default,
        options: Box::default(),
        threads: NonZeroUsize::MIN,
    }
}

fn trial() -> Trial {
    Trial {
        seed: i64::MIN,
        preset: Preset::Normal,
        structures: true,
        plan: crate::ChunkPlan::square(16, 8, 8).unwrap(),
    }
}

#[test]
fn rejects_empty_or_occupied_destinations_even_before_loading_data() {
    let root = tempfile::tempdir().unwrap();
    let req = request(root.path());
    fs::create_dir(&req.world).unwrap();
    for occupied in [false, true] {
        if occupied {
            fs::write(req.world.join("level.dat"), b"user").unwrap();
        }
        assert!(matches!(
            req.run(&Cancellation::default(), |_| ()),
            Err(Error::Exists(_))
        ));
        assert_eq!(
            fs::read_dir(&req.world).unwrap().count(),
            usize::from(occupied)
        );
    }
    assert_eq!(fs::read(req.world.join("level.dat")).unwrap(), b"user");
}

#[test]
fn input_error_and_cancellation_release_only_empty_reservations() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    let stop = Cancellation::default();
    assert!(matches!(req.run(&stop, |_| ()), Err(Error::Data(_))));
    assert!(!req.world.exists());
    req.area = square(513, [0, 0]);
    assert!(matches!(
        req.run(&stop, |_| panic!()),
        Err(Error::Generation(decorated::Error::Bounds))
    ));
    req.area = square(64, [0, 0]);
    assert!(matches!(
        req.run(&stop, |_| stop.cancel()),
        Err(Error::Cancelled)
    ));
    assert!(!req.world.exists());
}

#[test]
fn reservation_blocks_a_second_creator_and_keeps_unrelated_files() {
    let root = tempfile::tempdir().unwrap();
    let world = root.path().join("fresh");
    let result = storage::reserve(&world, &trial(), |stage| {
        let text = fs::read_to_string(stage.join("request.txt")).unwrap();
        assert!(text.contains(&i64::MIN.to_string()));
        assert!(!world.join(save::LEVEL).exists());
        assert!(matches!(
            storage::reserve(&world, &trial(), |_| Ok(())),
            Err(Error::Exists(_))
        ));
        fs::write(world.join("keep"), "other owner").unwrap();
        Err::<(), _>(Error::Cancelled)
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(
        fs::read_to_string(world.join("keep")).unwrap(),
        "other owner"
    );
    assert_eq!(fs::read_dir(world).unwrap().count(), 1);
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn cancel_at_publication_then_create_and_reopen() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.data = PathBuf::from(std::env::var_os("CRABGEN_DATA").unwrap());
    req.threads = NonZeroUsize::new(3).unwrap();
    let stop = Cancellation::default();
    let result = req.run(&stop, |phase| {
        assert!(!req.world.join(save::LEVEL).exists());
        if phase == Progress::Publishing {
            stop.cancel();
        }
    });
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(!req.world.exists());
    let report = req.run(&Cancellation::default(), |_| ()).unwrap();
    assert_eq!(report.coverage.terrain, 16);
    assert_eq!(report.neighbors, 660);
    assert_eq!(report.spawn, [-32, 69, 0]);
    assert_eq!(
        save::verify(&req.world, report.settings, &ChunkPlan::from(req.area)).unwrap(),
        report.coverage
    );
    assert_eq!(fs::read_dir(req.world).unwrap().count(), 3);
}

#[test]
fn publication_never_replaces_an_existing_level_file() {
    let root = tempfile::tempdir().unwrap();
    let world = root.path().join("blocked");
    let stop = Cancellation::default();
    let metadata = fresh::metadata(WorldSettings::normal(0), "Test", [0, 64, 0]).unwrap();
    let report = decorated::Report {
        prepared: 1,
        slots: 0,
        missing: std::collections::BTreeSet::new(),
        records: vec![],
        support: vec![],
    };
    let failed = storage::reserve(&world, &trial(), |stage| {
        let mut files = storage::write(
            stage,
            [(Dimension::Overworld, &report)],
            &metadata,
            &fresh::Options::default(),
            &stop,
        )?;
        files.compare(stage, &stop)?;
        fs::write(world.join(save::LEVEL), b"created after reservation").unwrap();
        files.publish(stage, &world)
    });
    assert!(matches!(failed, Err(Error::Io { .. })));
    assert_eq!(
        fs::read(world.join(save::LEVEL)).unwrap(),
        b"created after reservation"
    );
}

#[test]
fn supporting_record_is_checked_before_publication() {
    let root = tempfile::tempdir().unwrap();
    let stop = Cancellation::default();
    let metadata = fresh::metadata(WorldSettings::normal(0), "Test", [0, 64, 0]).unwrap();
    let report = decorated::Report {
        prepared: 1,
        slots: 0,
        missing: std::collections::BTreeSet::new(),
        records: vec![],
        support: vec![decorated::Record {
            position: [-1, 0],
            terrain: vec![1, 2, 3],
            points: None,
            entities: None,
            creatures: 0,
            carts: 0,
            guardians: 0,
            residents: 0,
        }],
    };
    let mut files = storage::write(
        root.path(),
        [(Dimension::Overworld, &report)],
        &metadata,
        &fresh::Options::default(),
        &stop,
    )
    .unwrap();
    let path = root.path().join(save::OVERWORLD).join("region/r.-1.0.mca");
    fs::write(path, b"truncated").unwrap();
    assert!(matches!(
        files.compare(root.path(), &stop),
        Err(Error::Region(_))
    ));
}

#[test]
#[ignore = "requires the local 26.4 cache with reports"]
fn superflat_save_uses_plains_in_every_outer_noise_palette() {
    use crabgen_nbt::{Limits, decode};
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.data = std::env::var_os("CRABGEN_DATA").unwrap().into();
    req.preset = Preset::Superflat;
    req.structures = false;
    let (trial, settings) = req.validate().unwrap();
    assert_eq!(settings.preset, req.preset);
    let pack = DataPack::open(&req.data).unwrap();
    let mut pool = Pool::new(1, 1, 8 << 20).unwrap();
    let (report, spawn) = trial
        .with_spawn(
            &pack,
            &mut pool,
            &Cancellation::default(),
            SpawnSearch::Climate,
            |_| (),
        )
        .unwrap();
    assert_eq!(spawn.block, [0, -60, 0]);
    assert_eq!(report.slots, 0);
    assert!(report.records.iter().all(|r| r.entities.is_none()));
    let mut outer = 0;
    for chunk in report.support {
        let doc = decode(&chunk.terrain, Limits::default()).unwrap();
        if !matches!(
            doc.root["status"].as_str(),
            Some("minecraft:terrain" | "minecraft:noise_biomes")
        ) {
            continue;
        }
        outer += 1;
        for section in doc.root["sections"].as_list().unwrap() {
            let biomes = &section.as_compound().unwrap()["noise_biomes"];
            let palette = biomes.as_compound().unwrap()["palette"].as_list().unwrap();
            assert_eq!(palette.len(), 1);
            assert_eq!(palette[0].as_str(), Some("minecraft:plains"));
        }
    }
    assert_eq!(outer, 28 + 36);
}

#[test]
fn validate_every_dimension_before_reserving_a_world() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    // One block off the chunk boundary makes a nominal 512 span 33 chunks.
    req.nether = Some(square(512, [-1, 0]));
    req.end = Some(square(128, [0, -1280]));
    for _ in 0..2 {
        assert!(matches!(
            req.run(&Cancellation::default(), |_| panic!()),
            Err(Error::Generation(decorated::Error::Bounds))
        ));
        assert!(!req.world.exists());
        std::mem::swap(&mut req.nether, &mut req.end);
    }
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn every_store_must_be_ready_before_publishing_a_three_dimension_world() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.data = std::env::var_os("CRABGEN_DATA").unwrap().into();
    req.nether = Some(square(32, [-64, 16]));
    req.end = Some(square(48, [0, 0]));
    req.threads = NonZeroUsize::new(2).unwrap();
    let cancel = Cancellation::default();
    let result = req.run(&cancel, |phase| {
        assert!(!req.world.join(save::LEVEL).exists());
        if phase == Progress::Generating(Dimension::End, Phase::Terrain) {
            cancel.cancel();
        }
    });
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(!req.world.exists());
    let report = req.run(&Cancellation::default(), |_| ()).unwrap();
    assert_eq!(report.coverage.terrain, 16);
    assert_eq!(report.additional.len(), 2);
    for ((dim, area), item) in req.additional().zip(report.additional) {
        assert_eq!(item.dimension, dim);
        assert_eq!(item.area, area);
        let plan = ChunkPlan::from(area);
        assert_eq!(item.coverage.terrain, plan.chunk_count());
        assert_eq!(
            item.neighbors,
            if dim == Dimension::Nether { 572 } else { 660 }
        );
        let read = save::visit_dimension(&req.world, report.settings, dim, &plan, |_| {
            Ok::<_, save::SaveError>(())
        })
        .unwrap();
        assert_eq!(read, item.coverage);
    }
}

#[test]
fn explicit_spawn_and_hardcore_conflicts_fail_before_generation() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.spawn = Spawn::Exact([-33, 69, 0]);
    assert!(matches!(
        req.validate(),
        Err(Error::Generation(decorated::Error::SpawnOutside([-3, 0])))
    ));
    req.spawn = Spawn::Exact([-32, 320, 0]);
    assert!(matches!(
        req.validate(),
        Err(Error::Metadata(fresh::Error::InvalidSpawn(_)))
    ));
    req.spawn = Spawn::Exact([-32, 69, 0]);
    req.options.border = Some(fresh::WorldBorder::new([0.0, 0.0], 32.0).unwrap());
    assert!(matches!(
        req.validate(),
        Err(Error::Metadata(fresh::Error::OutsideBorder(_)))
    ));
    req.options.border = None;
    req.options.hardcore = true;
    req.options.difficulty = fresh::Difficulty::Hard;
    req.validate().unwrap();
    req.options.bonus_chest = true;
    assert!(matches!(
        req.run(&Cancellation::default(), |_| panic!()),
        Err(Error::Metadata(fresh::Error::Hardcore))
    ));
    assert!(!req.world.exists());
}

#[test]
fn corrupt_border_prevents_publication_even_in_an_ungenerated_dimension() {
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.options.border = Some(fresh::WorldBorder::new([0.0, 0.0], 512.0).unwrap());
    let settings = WorldSettings::normal(0);
    let metadata =
        fresh::metadata_with_options(settings, &req.name, [0, 70, 0], &req.options).unwrap();
    let stop = Cancellation::default();
    let result = storage::reserve(&req.world, &trial(), |stage| {
        let mut files = storage::write(stage, [], &metadata, &req.options, &stop)?;
        fs::write(stage.join(fresh::BORDERS[2]), b"truncated").unwrap();
        files.compare(stage, &stop)?;
        files.publish(stage, &req.world)
    });
    assert!(
        matches!(result,Err(Error::MetadataMismatch(path)) if path==Path::new(fresh::BORDERS[2]))
    );
    assert!(!req.world.exists());
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn bonus_chest_and_rules_are_in_the_initialized_world() {
    use crabgen_nbt::Tag;
    let root = tempfile::tempdir().unwrap();
    let mut req = request(root.path());
    req.data = std::env::var_os("CRABGEN_DATA").unwrap().into();
    req.seed = 12345;
    req.preset = Preset::Superflat;
    req.spawn = Spawn::Exact([-4, -60, 3]);
    req.options.bonus_chest = true;
    req.options.rules.set("spawn_mobs", "false").unwrap();
    req.options.border = Some(fresh::WorldBorder::new([0.5, -0.5], 128.0).unwrap());
    let report = req.run(&Cancellation::default(), |_| ()).unwrap();
    assert_eq!(report.spawn, [-4, -60, 3]);
    for path in fresh::BORDERS.into_iter().chain([fresh::GAME_RULES]) {
        assert!(req.world.join(path).is_file());
    }
    let meta = save::inspect(&req.world).unwrap();
    assert_eq!(
        meta.generation.root["data"].as_compound().unwrap()["bonus_chest"],
        Tag::Byte(1)
    );
    let mut chests = Vec::new();
    save::visit_records(
        &req.world,
        report.settings,
        &ChunkPlan::from(req.area),
        |record| {
            if record.store == save::Store::Terrain {
                for block in record.document.root["block_entities"].as_list().unwrap() {
                    let tag = block.as_compound().unwrap();
                    if tag.get("LootTable").and_then(Tag::as_str)
                        == Some(crabgen_java_26_4::bonus::LOOT)
                    {
                        chests.push(["x", "y", "z"].map(|axis| tag[axis].as_int().unwrap()));
                    }
                }
            }
            Ok::<_, save::SaveError>(())
        },
    )
    .unwrap();
    assert_eq!(chests.len(), 1);
    let [x, y, z] = chests[0];
    assert_eq!([x >> 4, y, z >> 4], [-1, -60, 0]);
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn batch_isolates_cancellation_and_preserves_standalone_bytes() {
    let root = tempfile::tempdir().unwrap();
    let mut first = request(root.path());
    first.data = PathBuf::from(std::env::var_os("CRABGEN_DATA").unwrap());
    first.threads = NonZeroUsize::new(2).unwrap();
    let mut second = first.clone();
    second.world = root.path().join("secondary");
    second.end = Some(square(32, [0, 0]));
    second.spawn = Spawn::Exact([0, 150, 0]);
    second.seed = 12345;
    let mut third = first.clone();
    third.world = root.path().join("cancelled");
    let stops = [
        Cancellation::default(),
        Cancellation::default(),
        Cancellation::default(),
    ];
    stops[2].cancel();
    let batch = batch::Request {
        worlds: vec![first.clone(), second.clone(), third.clone()],
        budget: batch::Budget {
            threads: NonZeroUsize::new(3).unwrap(),
            ..batch::Budget::default()
        },
    };
    let mut last = [None; 3];
    let report = batch
        .run(&stops, |index, state| {
            last[index] = Some(state);
        })
        .unwrap();
    assert_eq!(report.saved(), 2, "{report}");
    assert_eq!(
        last,
        [
            Some(batch::State::Saved),
            Some(batch::State::Saved),
            Some(batch::State::Cancelled)
        ]
    );
    assert!(!third.world.exists());
    for (index, mut single) in [first, second].into_iter().enumerate() {
        let baseline = root.path().join(format!("solo{index}"));
        let from = std::mem::replace(&mut single.world, baseline);
        single.threads = NonZeroUsize::MIN;
        single.run(&Cancellation::default(), |_| {}).unwrap();
        assert_same_tree(&from, &single.world);
    }
}

fn assert_same_tree(left: &Path, right: &Path) {
    let entries = |path: &Path| {
        path.read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let names = entries(left);
    assert_eq!(names, entries(right));
    for name in names {
        let (a, b) = (left.join(&name), right.join(name));
        if a.is_dir() {
            assert_same_tree(&a, &b);
        } else {
            assert!(
                fs::read(&a).unwrap() == fs::read(&b).unwrap(),
                "different bytes in {}",
                a.display()
            );
        }
    }
}
