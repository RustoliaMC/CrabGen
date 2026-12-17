use super::*;

#[test]
fn halos_cross_the_origin_without_adding_targets() {
    let plan = ChunkPlan::square(512, 0, 0).unwrap();
    let grid = Grid::new(&plan).unwrap();
    assert_eq!(grid.first, [-19, -19]);
    assert_eq!(grid.last, [18, 18]);
    assert_eq!(grid.positions().count(), 38 * 38);
    assert_eq!(grid.positions().nth(38), Some([-19, -18]));
    assert_eq!(plan.chunk_count(), 1024);
    assert_eq!(support_counts(&grid), [132, 140, 148, 1472]);
}

fn support_counts(grid: &Grid) -> [usize; 4] {
    let mut counts = [0; 4];
    let mut unique = BTreeSet::new();
    for &(at, stage) in grid.support() {
        assert!(!grid.is_target(at));
        assert!(unique.insert(at));
        let slot = match stage {
            Dependency::InitializeLight => 0,
            Dependency::Terrain => 1,
            Dependency::NoiseBiomes => 2,
            Dependency::StructureStarts => 3,
        };
        counts[slot] += 1;
    }
    counts
}

#[test]
fn direct_and_forced_footprints_match_the_stock_pyramid() {
    let direct = Grid::new(&ChunkPlan::square(1, -8, 8).unwrap()).unwrap();
    assert_eq!(support_counts(&direct), [8, 16, 24, 480]);
    let forced = Grid::new(&ChunkPlan::square(80, -8, 8).unwrap()).unwrap();
    assert_eq!(support_counts(&forced), [24, 32, 40, 608]);
    let mut terrain = direct.positions().collect::<Vec<_>>();
    let mut order = Vec::new();
    let slots = direct
        .decorate_windows(
            &mut terrain,
            &Cancellation::default(),
            &mut |_| {},
            |window| {
                let [x, z] = *window[4];
                assert_eq!(*window[0], [x - 1, z - 1]);
                assert_eq!(*window[8], [x + 1, z + 1]);
                order.push([x, z]);
                Ok(1)
            },
        )
        .unwrap();
    assert_eq!(slots, 9);
    assert_eq!(
        order,
        (-2..=0)
            .flat_map(|x| (-1..=1).map(move |z| [x, z]))
            .collect::<Vec<_>>()
    );
}

#[test]
fn rejects_oversize_and_world_boundary_before_allocating() {
    for plan in [
        ChunkPlan::square(512, 1, 0),
        ChunkPlan::square(1, 29_999_983, 0),
        ChunkPlan::square(1, -29_999_984, 0),
    ] {
        assert!(matches!(Grid::new(&plan.unwrap()), Err(Error::Bounds)));
    }
}

#[test]
fn collection_preserves_input_order_and_rejects_missing_results() {
    let mut pool = Pool::new(3, 1, 3).unwrap();
    let stop = Cancellation::default();
    let run = |pool: &mut Pool, n| {
        parallel(
            &mut Compute::Dedicated(pool),
            &stop,
            (0..17).rev(),
            n,
            1,
            |_| (),
            |(), i| Ok(i),
        )
    };
    assert_eq!(
        run(&mut pool, 17).unwrap(),
        (0..17).rev().collect::<Vec<_>>()
    );
    assert!(matches!(run(&mut pool, 18), Err(Error::Incomplete(_))));
    stop.cancel();
    assert!(matches!(run(&mut pool, 17), Err(Error::Cancelled)));
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn camp_dispatch_saves_both_cushions() {
    use crabgen_nbt::{Limits, Tag, decode};
    let pack = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let mut pool = Pool::new(2, 1, 16 << 20).unwrap();
    let result = Trial {
        plan: ChunkPlan::square(16, 184, -184).unwrap(),
        seed: 0,
        preset: Preset::Normal,
        structures: true,
    }
    .run(&pack, &mut pool, &Cancellation::default())
    .unwrap();
    assert!(result.missing.is_empty());
    assert_eq!(result.records.len(), 1);
    let chunk = &result.records[0];
    assert_eq!(chunk.position, [11, -12]);
    assert_eq!(chunk.residents, 2);
    let doc = decode(chunk.entities.as_deref().unwrap(), Limits::default()).unwrap();
    let entities = doc.root["Entities"].as_list().unwrap();
    let cushions = entities
        .iter()
        .filter_map(Tag::as_compound)
        .filter(|e| e["id"].as_str() == Some("minecraft:cushion"))
        .collect::<Vec<_>>();
    assert_eq!(cushions.len(), 2);
    assert_ne!(cushions[0]["UUID"], cushions[1]["UUID"]);
}

#[test]
fn spawn_only_reads_requested_full_targets() {
    let plan = ChunkPlan::square(16, -8, 8).unwrap();
    let grid = Grid::new(&plan).unwrap();
    assert!(grid.is_target([-1, 0]));
    for at in [
        [0, 0],
        [-2, 0],
        [-1, -1],
        [-1, 1],
        [0, 1000],
        [i32::MIN, i32::MAX],
    ] {
        assert!(!grid.is_target(at));
    }
    let origin = spawn::Origin::near([-1, 15]).unwrap();
    assert_eq!(origin.chunk(), [-1, 0]);
    assert!(spawn::Origin::near([i32::MAX, 0]).is_err());
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn climate_search_uses_live_negative_chunk_across_worker_counts() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let stop = Cancellation::default();
    let trial = Trial {
        seed: 0,
        preset: Preset::Normal,
        structures: true,
        plan: ChunkPlan::square(64, 0, 0).unwrap(),
    };
    for threads in [1, 3] {
        let mut pool = Pool::new(threads, 1, 24 << 20).unwrap();
        let (result, spawn) = trial
            .with_spawn(&data, &mut pool, &stop, SpawnSearch::Climate, |_| ())
            .unwrap();
        // The two-processor stock run has this oak canopy. The first
        // six-processor run instead reached Y 70 on birch at this X/Z.
        assert_eq!(spawn.block, [-32, 69, 0]);
        assert_eq!(spawn.inspected, 1);
        assert!(!spawn.fallback);
        assert_eq!(result.records.len(), 16);
        assert!(matches!(
            trial.with_spawn(
                &data,
                &mut pool,
                &stop,
                SpawnSearch::Near([2048, 32]),
                |_| ()
            ),
            Err(Error::SpawnOutside([128, 2]))
        ));
    }
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn snowy_village_includes_all_template_residents() {
    use crabgen_nbt::{Limits, Tag, decode};
    let pack = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let mut pool = Pool::new(3, 1, 24 << 20).unwrap();
    let trial = Trial {
        seed: 12_345,
        plan: ChunkPlan::square(224, 16_112, 16_720).unwrap(),
        preset: Preset::Normal,
        structures: true,
    };
    let (report, spawn) = trial
        .with_spawn(
            &pack,
            &mut pool,
            &Cancellation::default(),
            SpawnSearch::Near([16_112, 16_720]),
            |_| (),
        )
        .unwrap();
    assert_eq!(spawn.block, [16_112, 63, 16_720]);
    assert_eq!(
        report.records.iter().map(|r| r.residents).sum::<usize>(),
        21
    );
    let mut counts = std::collections::BTreeMap::new();
    for payload in report
        .records
        .iter()
        .filter_map(|record| record.entities.as_ref())
    {
        let doc = decode(payload, Limits::default()).unwrap();
        for mob in doc.root["Entities"]
            .as_list()
            .unwrap()
            .iter()
            .filter_map(Tag::as_compound)
        {
            let name = mob["id"].as_str().unwrap().to_owned();
            *counts.entry(name).or_insert(0) += 1;
        }
    }
    assert_eq!(counts["minecraft:villager"], 11);
    assert_eq!(counts["minecraft:iron_golem"], 1);
    assert_eq!(counts["minecraft:cat"], 3);
}

#[test]
fn skipped_corners_are_partial_and_cannot_host_spawn() {
    use crate::selection::{Selection, Shape, Size};
    for shape in Shape::ALL {
        let area = Selection::centered(shape, [-8, 8], Size::Side(448)).unwrap();
        let grid = Grid::new(&ChunkPlan::from(area)).unwrap();
        let mut targets = Vec::new();
        for at in grid.positions() {
            let pos = crabgen_anvil::ChunkPos::new(at[0], at[1]);
            assert_eq!(grid.is_target(at), area.contains(pos));
            if area.contains(pos) {
                targets.push(at);
            }
        }
        assert_eq!(targets.len() as u64, area.chunk_count());
        let actual = grid
            .support()
            .iter()
            .copied()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(actual.len(), grid.support().len());
        for x in grid.first[0] - 8..=grid.last[0] + 8 {
            for z in grid.first[1] - 8..=grid.last[1] + 8 {
                let min = targets
                    .iter()
                    .map(|t| (t[0] - x).abs().max((t[1] - z).abs()))
                    .min()
                    .unwrap();
                let expected = match min {
                    1 => Some(Dependency::InitializeLight),
                    2 => Some(Dependency::Terrain),
                    3 => Some(Dependency::NoiseBiomes),
                    4..=11 => Some(Dependency::StructureStarts),
                    _ => None,
                };
                assert_eq!(actual.get(&[x, z]).copied(), expected, "{shape} {x} {z}");
            }
        }
    }
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn shaped_records_equal_square_targets_with_partial_corners() {
    use crate::selection::{Selection, Shape, Size};
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let area = Selection::centered(Shape::Star, [0, 0], Size::Side(128)).unwrap();
    let trial = Trial {
        plan: ChunkPlan::from(area),
        seed: 0,
        preset: Preset::Superflat,
        structures: false,
    };
    let mut pool = Pool::new(2, 1, 16 << 20).unwrap();
    let stop = Cancellation::default();
    let (report, spawn) = trial
        .with_spawn(&data, &mut pool, &stop, SpawnSearch::Near([0, 0]), |_| ())
        .unwrap();
    assert_eq!(spawn.block, [0, -60, 0]);
    assert_eq!(report.records.len() as u64, area.chunk_count());
    assert_eq!(
        report.support.len(),
        Grid::new(&trial.plan).unwrap().support().len()
    );
    assert_eq!(report.prepared, 14 * 14);
    let square = Trial {
        plan: ChunkPlan::square(128, 0, 0).unwrap(),
        ..trial
    };
    let baseline = square.run(&data, &mut pool, &stop).unwrap();
    for record in report.records {
        let [x, z] = record.position;
        assert!(area.contains(crabgen_anvil::ChunkPos::new(x, z)));
        let single = baseline
            .records
            .iter()
            .find(|other| other.position == [x, z])
            .unwrap();
        assert!(record.terrain == single.terrain);
        assert_eq!(record.entities, single.entities);
        assert_eq!(record.points, single.points);
    }
    let mut corner = None;
    for record in report.support {
        let [x, z] = record.position;
        assert!(!area.contains(crabgen_anvil::ChunkPos::new(x, z)));
        if area.x().contains(&x) && area.z().contains(&z) {
            corner = Some([x * 16, -60, z * 16]);
        }
    }
    assert!(matches!(
        trial.with_spawn(
            &data,
            &mut pool,
            &stop,
            SpawnSearch::Exact(corner.unwrap()),
            |_| ()
        ),
        Err(Error::SpawnOutside(_))
    ));
}
