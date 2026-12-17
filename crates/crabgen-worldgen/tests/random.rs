//! Compare public stream behavior with a transcript from vanilla Java 26.4.

#![cfg(test)]

use crabgen_worldgen::random::{
    InvalidBound, LegacyRandom, PositionalRandom, RandomSource, WorldgenRandom, Xoroshiro,
    coordinate_seed, java_string_hash,
};
use std::fmt::Write;

const VECTORS: &str = include_str!("reference/26.4.txt");

fn sample_sequence(source: &mut impl RandomSource) -> String {
    let mut draws = format!(
        "{} {} {} {} {}",
        source.next_long(),
        source.next_int(),
        source.next_bool(),
        source.next_float().to_bits(),
        source.next_double().to_bits()
    );
    for bound in [1, 16, 63, 1_073_741_825, 1_431_655_766, i32::MAX] {
        let draw = source.next_int_bound(bound).unwrap();
        assert!((0..bound).contains(&draw));
        write!(draws, " {draw}").unwrap();
    }
    source.consume(262);
    write!(draws, " {}", source.next_long()).unwrap();
    draws
}

fn sample_forks(source: &mut impl RandomSource) -> String {
    let key = source.fork_positional();
    format!(
        "{} {} {} {} {} {}",
        key.at(-12_345_678, -64, 29_999_983).next_long(),
        key.by_name("minecraft:temperature").next_long(),
        key.by_name("🦀\0世界").next_long(),
        key.by_seed(-17).next_long(),
        source.fork().next_long(),
        source.next_long()
    )
}

fn sample_worldgen(source: impl RandomSource, seed: i64) -> String {
    let mut counted = WorldgenRandom::new(source);
    let decoration = counted.set_decoration_seed(seed, 16_128, -16_640);
    counted.set_feature_seed(decoration, 21, 8);
    let feature = counted.next_long();
    counted.set_large_feature_seed(seed, -1_008, 1_039);
    let large_feature = counted.next_long();
    counted.set_large_feature_with_salt(seed, i32::MAX, i32::MIN, 10_387_313);
    format!(
        "{decoration} {feature} {large_feature} {} {}",
        counted.next_long(),
        counted.count()
    )
}

fn check<'a>(
    expected: &mut impl Iterator<Item = &'a str>,
    name: &str,
    mut source: impl RandomSource,
    seed: i64,
    wrap: bool,
) {
    let prefix = format!("{name} {seed}");
    let seq = sample_sequence(&mut source);
    assert_eq!(expected.next().unwrap(), format!("{prefix} seq {seq}"));
    source.set_seed(seed);
    let forks = sample_forks(&mut source);
    assert_eq!(expected.next().unwrap(), format!("{prefix} fork {forks}"));
    if wrap {
        let worldgen = sample_worldgen(source, seed);
        assert_eq!(
            expected.next().unwrap(),
            format!("{prefix} worldgen {worldgen}")
        );
    }
}

#[test]
fn java_26_4_transcript() {
    let mut lines = VECTORS.lines();
    for seed in [0, 1, -1, 12_345, i64::MIN, i64::MAX, 0x0123_4567_89ab_cdef] {
        check(
            &mut lines,
            "LegacyRandomSource",
            LegacyRandom::new(seed),
            seed,
            true,
        );
        check(
            &mut lines,
            "XoroshiroRandomSource",
            Xoroshiro::new(seed),
            seed,
            true,
        );
        check(
            &mut lines,
            "WorldgenRandom",
            WorldgenRandom::new(Xoroshiro::new(seed)),
            seed,
            false,
        );
    }
    let fallback = Xoroshiro::from_words(0, 0).next_long();
    assert_eq!(lines.next().unwrap(), format!("zero {fallback}"));
    let hash = java_string_hash("🦀\0世界");
    assert_eq!(lines.next().unwrap(), format!("hash {hash}"));
    let coord = coordinate_seed(-12_345_678, -64, 29_999_983);
    let extreme = coordinate_seed(i32::MIN, i32::MAX, -1);
    assert_eq!(lines.next().unwrap(), format!("coord {coord} {extreme}"));
    assert_eq!(lines.next(), None);
}

#[test]
fn invalid_bounds_never_advance_streams() {
    fn verify(mut source: impl RandomSource + Clone) {
        let mut reference = source.clone();
        for bound in [0, -1, i32::MIN] {
            assert_eq!(source.next_int_bound(bound), Err(InvalidBound(bound)));
        }
        assert_eq!(source.next_long(), reference.next_long());
    }
    verify(Xoroshiro::new(12_345));
    verify(LegacyRandom::new(12_345));
    verify(WorldgenRandom::new(Xoroshiro::new(12_345)));
}

#[test]
fn changing_world_and_coordinate_order_preserves_streams() {
    let keys = [-1, 12_345].map(|seed| Xoroshiro::new(seed).fork_positional());
    let expected = keys.map(|key| {
        std::array::from_fn::<_, 128, _>(|x| key.at(i32::try_from(x).unwrap(), -1, 0).next_long())
    });
    let mut order = LegacyRandom::new(77);
    let mut locations = std::array::from_fn::<_, 256, _>(|i| (i / 128, i % 128));
    for end in (1..locations.len()).rev() {
        let index = order
            .next_int_bound(i32::try_from(end + 1).unwrap())
            .unwrap();
        locations.swap(end, usize::try_from(index).unwrap());
    }
    for (world, x) in locations {
        let key = keys[world];
        let actual = key.at(i32::try_from(x).unwrap(), -1, 0).next_long();
        assert_eq!(actual, expected[world][x]);
    }
}
