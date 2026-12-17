use super::*;
use crate::selection::{Selection, Shape, Size};

fn check(plan: &ChunkPlan, spawn: Option<i32>) {
    let grid = Grid::bounded(plan, MAX_AXIS).unwrap();
    let expected: Vec<_> = (grid.first[0]..=grid.last[0]).collect();
    let first = *plan.x().start();
    let last = *plan.x().end();
    for batch in 1..=BATCH {
        let schedule = Schedule::new(&grid, spawn, batch).unwrap();
        let mut generated = vec![];
        let mut finished = vec![];
        let mut centers = vec![];
        let mut spawned = false;
        for band in &schedule.bands {
            generated.extend(band.load.clone());
            centers.extend(band.centers.clone());
            finished.extend(band.finish.clone());
            assert_eq!(generated.last(), Some(band.live.end()));
            assert!(band.live.contains(&(band.centers.start() - 1)));
            assert!(band.live.contains(&(band.centers.end() + 1)));
            if band.resolve_spawn {
                assert!(!spawned);
                spawned = true;
                for x in spawn.unwrap() - SEARCH - 1..=spawn.unwrap() + SEARCH + 1 {
                    if (first - 1..=last + 1).contains(&x) {
                        assert!(band.live.contains(&x));
                    }
                }
            }
            for x in band.finish.clone() {
                if (first - 2..=last + 2).contains(&x) {
                    assert!(band.live.contains(&(x - 1)));
                    assert!(band.live.contains(&(x + 1)));
                }
                if !spawned && let Some(origin) = spawn {
                    assert!(x < origin - SEARCH - 2);
                }
                assert!(*band.centers.end() == last + 1 || x + OWNER <= *band.centers.end());
            }
        }
        assert_eq!(spawned, spawn.is_some());
        assert_eq!(generated, expected);
        assert_eq!(centers, (first - 1..=last + 1).collect::<Vec<_>>());
        assert_eq!(finished, (first - RANGE..=last + RANGE).collect::<Vec<_>>());
        assert!(schedule.peak_chunks <= 24 * grid.depth);
    }
}

#[test]
fn retain_spawn_and_owner_windows_for_any_band_alignment() {
    for side in [1, 32, 192, 512, 1024, 2048] {
        let plan = ChunkPlan::square(side, 0, 0).unwrap();
        check(&plan, None);
        for x in [*plan.x().start(), *plan.x().end(), 0, -1] {
            if plan.x().contains(&x) {
                check(&plan, Some(x));
            }
        }
    }
}

#[test]
fn wide_rows_carry_bits_both_ways_without_duplicate_neighbors() {
    for chunks in [31_u32, 42, 43, 52, 53, 54, 63, 64, 65, 106, 107, 128] {
        let area = Selection::centered(
            Shape::Rectangle,
            [-96 + (chunks % 2).cast_signed() * 8, 16],
            Size::Dimensions([chunks * 16, 64]),
        )
        .unwrap();
        let plan = ChunkPlan::from(area);
        let schedule = Schedule::plan(&plan, None).unwrap();
        let size = |d: u64| (u64::from(chunks) + 2 * d) * (4 + 2 * d);
        assert_eq!(
            schedule.counts,
            Counts {
                full: size(0),
                initialized: size(1) - size(0),
                terrain: size(2) - size(1),
                noise_biomes: size(3) - size(2),
                starts: size(11) - size(3)
            }
        );
    }
    assert!(Schedule::plan(&ChunkPlan::square(2048, -1, 0).unwrap(), None).is_err());
}
