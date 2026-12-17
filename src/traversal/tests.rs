use super::*;
use std::collections::HashSet;

fn key(x: i32, z: i32) -> RegionPos {
    RegionPos::new(x, z).unwrap()
}

#[test]
fn traversal_revision_one() {
    assert_eq!(REVISION, 1);
    let plan = ChunkPlan::square(512, 0, 0).unwrap();
    let order: Vec<_> = plan.regions().map(|m| m.position()).collect();
    assert_eq!(order, [key(-1, -1), key(-1, 0), key(0, 0), key(0, -1)]);
    let four: Vec<_> = hilbert(key(0, 0), key(3, 3), |_| [u32::MAX; 32])
        .map(|m| (m.position().x(), m.position().z()))
        .collect();
    assert_eq!(
        four,
        [
            (0, 0),
            (1, 0),
            (1, 1),
            (0, 1),
            (0, 2),
            (0, 3),
            (1, 3),
            (1, 2),
            (2, 2),
            (2, 3),
            (3, 3),
            (3, 2),
            (3, 1),
            (2, 1),
            (2, 0),
            (3, 0),
        ]
    );
}

fn compare_membership(plan: &ChunkPlan) {
    let mut seen = HashSet::new();
    let mut positions = HashSet::new();
    let mut total = 0_u64;
    for mask in plan.regions() {
        assert!(positions.insert(mask.position()));
        assert_eq!(mask.chunks().len(), usize::from(mask.chunk_count()));
        let bits: u32 = mask.rows().iter().map(|v| v.count_ones()).sum();
        assert_eq!(bits, u32::from(mask.chunk_count()));
        let mut last = None;
        for chunk in mask.chunks() {
            assert_eq!(chunk.region(), mask.position());
            assert!(mask.contains(chunk));
            assert!(last.is_none_or(|slot| slot < chunk.slot()));
            last = Some(chunk.slot());
            assert!(seen.insert(chunk));
        }
        total += u64::from(mask.chunk_count());
    }
    let expected: HashSet<_> = plan
        .z()
        .flat_map(|z| plan.x().map(move |x| ChunkPos::new(x, z)))
        .collect();
    assert_eq!(seen, expected);
    assert_eq!(positions.len() as u64, plan.region_count());
    assert_eq!(total, plan.chunk_count());
}

#[test]
fn pilot_and_aligned_regions() {
    let single = ChunkPlan::square(512, 256, 256).unwrap();
    compare_membership(&single);
    assert_eq!(single.region_count(), 1);
    let mask = single.regions().next().unwrap();
    assert_eq!(mask.position(), key(0, 0));
    assert_eq!(mask.rows(), &[u32::MAX; 32]);
    for (x, z) in [(0, 0), (16384, 16384), (-16384, -16384)] {
        let plan = ChunkPlan::square(512, x, z).unwrap();
        compare_membership(&plan);
        assert_eq!(plan.region_count(), 4);
        assert!(plan.regions().all(|mask| mask.chunk_count() == 256));
    }
}

#[test]
fn clipped_squares_match_simple_enumeration() {
    for side in [1, 2, 15, 16, 17, 31, 32, 63, 127, 511, 512, 513, 1025] {
        for (x, z) in [
            (-513, -511),
            (-256, 256),
            (-17, 15),
            (-1, 0),
            (0, 0),
            (9, 17),
            (511, -512),
            (1234, 4321),
        ] {
            compare_membership(&ChunkPlan::square(side, x, z).unwrap());
        }
    }
    for (x, z) in [(-29_999_984, 29_999_983), (29_999_983, -29_999_984)] {
        compare_membership(&ChunkPlan::square(1, x, z).unwrap());
    }
}

// Independent distance-to-point conversion. Grow a small curve from the
// low base-4 digit outwards, then discard padded cells after enumeration.
fn reference(side: i32, mut distance: i32) -> [i32; 2] {
    let (mut x, mut z) = (0, 0);
    let mut span = 1;
    while span < side {
        let east = (distance >> 1) & 1;
        let south = (distance ^ east) & 1;
        if south == 0 {
            if east == 1 {
                x = span - 1 - x;
                z = span - 1 - z;
            }
            std::mem::swap(&mut x, &mut z);
        }
        x += span * east;
        z += span * south;
        distance >>= 2;
        span *= 2;
    }
    [x, z]
}

#[test]
fn rectangular_pruning_preserves_hilbert_index_order() {
    for width in 1_i32..=17 {
        for height in 1_i32..=17 {
            let side = width
                .max(height)
                .cast_unsigned()
                .next_power_of_two()
                .cast_signed();
            let expected: Vec<_> = (0..side * side)
                .map(|i| reference(side, i))
                .filter(|[x, z]| *x < width && *z < height)
                .map(|[x, z]| key(x - 8, z - 3))
                .collect();
            let actual: Vec<_> = hilbert(key(-8, -3), key(width - 9, height - 4), |_| [1; 32])
                .map(|mask| mask.position())
                .collect();
            assert_eq!(actual, expected, "{width} by {height}");
        }
    }
}

#[test]
fn arbitrary_masks_drop_empty_regions_and_holes() {
    let missing = key(-1, 0);
    let mut called = HashSet::new();
    let mut seen = HashSet::new();
    let mut count = 0_u64;
    let include = |x: i32, z: i32| (x - 3 * z).rem_euclid(7) == 0 && !(x < 0 && z >= 0);
    let regions = hilbert(key(-1, -1), key(1, 0), |pos| {
        assert!(called.insert(pos));
        std::array::from_fn(|row| {
            let z = pos.z() * 32 + i32::try_from(row).unwrap();
            let mut bits = 0;
            for x in 0..32 {
                if include(pos.x() * 32 + x, z) {
                    bits |= 1 << x;
                }
            }
            bits
        })
    });
    for mask in regions {
        assert_ne!(mask.position(), missing);
        count += u64::from(mask.chunk_count());
        for chunk in mask.chunks() {
            assert!(mask.contains(chunk));
            assert!(!mask.contains(ChunkPos::new(chunk.x + 32, chunk.z)));
            assert!(seen.insert(chunk));
        }
    }
    assert_eq!(called.len(), 6);
    assert_eq!(seen.len() as u64, count);
    for z in -32..32 {
        for x in -32..64 {
            assert_eq!(seen.contains(&ChunkPos::new(x, z)), include(x, z));
        }
    }
}

#[test]
fn callbacks_are_lazy_and_region_iterators_fuse() {
    let calls = std::cell::Cell::new(0);
    let mut regions = hilbert(key(-1, -1), key(0, 0), |_| {
        calls.set(calls.get() + 1);
        let mut rows = [0; 32];
        if calls.get() == 2 {
            rows[31] = 1 << 31;
        }
        rows
    });
    assert_eq!(calls.get(), 0);
    let mut chunks = regions.next().unwrap().chunks();
    assert_eq!(calls.get(), 2);
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks.next(), Some(ChunkPos::new(-1, 31)));
    assert_eq!(chunks.len(), 0);
    assert!(chunks.next().is_none());
    assert!(chunks.next().is_none());
    assert!(regions.next().is_none());
    assert!(regions.next().is_none());
    assert_eq!(calls.get(), 4);
    for end in [key(1, -1), key(-1, 1)] {
        assert_eq!(
            hilbert(key(0, 0), end, |_| panic!("empty rectangle")).count(),
            0
        );
    }
}

#[test]
fn seek_and_clone_match_uninterrupted_traversal() {
    let plan = ChunkPlan::square(4811, -61, 1037).unwrap();
    let full: Vec<_> = plan.regions().collect();
    for skipped in 0..=full.len() {
        let mut remainder = plan.regions();
        if skipped > 0 {
            assert_eq!(remainder.nth(skipped - 1), Some(full[skipped - 1].clone()));
        }
        assert_eq!(
            remainder.size_hint(),
            (full.len() - skipped, Some(full.len() - skipped))
        );
        assert_eq!(remainder.clone().last(), full[skipped..].last().cloned());
        assert_eq!(remainder.collect::<Vec<_>>(), full[skipped..]);
    }
    let mut exhausted = plan.regions();
    assert_eq!(exhausted.nth(usize::MAX), None);
    assert_eq!(exhausted.next(), None);
    assert_eq!(exhausted.size_hint(), (0, Some(0)));
}

#[test]
fn thin_domains_skip_the_enclosing_square() {
    // Either padded square would have over 17 billion candidate leaves.
    for end in [key(65536, 0), key(0, 65536)] {
        let mut visits = 0;
        let count = hilbert(key(0, 0), end, |pos| {
            assert!(pos.x() <= end.x() && pos.z() <= end.z());
            visits += 1;
            [0; 32]
        })
        .count();
        assert_eq!(visits, 65537);
        assert_eq!(count, 0);
    }
}

#[test]
fn extreme_anvil_regions_keep_all_slots_addressable() {
    let min = ChunkPos::new(i32::MIN, i32::MIN).region();
    let max = ChunkPos::new(i32::MAX, i32::MAX).region();
    for key in [min, max] {
        let mask = hilbert(key, key, |_| [u32::MAX; 32]).next().unwrap();
        assert_eq!(mask.chunk_count(), 1024);
        assert!(mask.chunks().all(|chunk| mask.contains(chunk)));
        let edge = if key == min { i32::MIN } else { i32::MAX };
        assert!(mask.contains(ChunkPos::new(edge, edge)));
    }
    let mut full = Curve::new(min, max);
    assert_eq!(full.remaining(), 1 << 54);
    assert_eq!(full.advance(0), Some(min));
    assert_eq!(full.advance((1 << 54) - 2), Some(key(max.x(), min.z())));
    assert_eq!(full.advance(0), None);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn entire_world_count_and_seek_are_bounded() {
    let world = ChunkPlan::square(59_999_968, 0, 0).unwrap();
    assert_eq!(world.chunk_count(), 14_062_485_000_004);
    assert_eq!(world.region_count(), 13_733_027_344);
    assert_eq!(world.regions().count(), 13_733_027_344);
    let mut regions = world.regions();
    assert_eq!(regions.len(), 13_733_027_344);
    let first = regions.next().unwrap();
    assert_eq!(first.position(), key(-58594, -58594));
    assert_eq!(
        first.chunks().next(),
        Some(ChunkPos::new(-1_874_999, -1_874_999))
    );
    let last = regions.clone().last().unwrap();
    let before_last = regions.len() - 2;
    let previous = regions.nth(before_last).unwrap();
    assert_ne!(previous.position(), last.position());
    assert_eq!(regions.len(), 1);
    assert_eq!(regions.next(), Some(last));
    assert_eq!(regions.next(), None);
}

#[test]
fn generation_plan_and_shape_iterators_agree_on_all_outlines() {
    use crate::selection::{Selection, Shape, Size};
    for shape in Shape::ALL {
        for center in [[0, 0], [-511, -1], [512, 520]] {
            let area = Selection::centered(shape, center, Size::Side(2503)).unwrap();
            let plan = ChunkPlan::from(area);
            let expected: Vec<_> = area.regions().collect();
            assert_eq!(plan.regions().collect::<Vec<_>>(), expected);
            assert_eq!(plan.regions().len(), expected.len());
            assert_eq!(plan.region_count(), area.region_count());
            assert_eq!(plan.chunk_count(), area.chunk_count());
            assert_eq!(plan.regions().last().as_ref(), expected.last());
            for (i, mask) in expected.iter().enumerate() {
                let mut positions = plan.regions();
                assert_eq!(positions.nth(i).as_ref(), Some(mask));
                assert_eq!(positions.len(), expected.len() - i - 1);
                assert!(mask.chunks().all(|p| plan.contains(p)));
            }
            let mut end = plan.regions();
            assert_eq!(end.nth(expected.len()), None);
            assert_eq!(end.len(), 0);
            assert_eq!(end.next(), None);
        }
    }
}
