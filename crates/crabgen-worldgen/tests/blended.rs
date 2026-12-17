//! Exact JVM samples plus rolling grid checks for the blended terrain sampler.

#![cfg(test)]

use crabgen_worldgen::{
    noise::{BlendedNoise, BlendedParameters},
    random::{LegacyRandom, PositionalRandom, RandomSource, Xoroshiro},
};

const SURFACE: BlendedParameters = BlendedParameters {
    xz_scale: 0.25,
    y_scale: 0.125,
    xz_factor: 80.,
    y_factor: 160.,
    smear_scale_multiplier: 8.,
};
const POINTS: [[i32; 3]; 10] = [
    [0, 0, 0],
    [0, -64, 0],
    [0, 319, 0],
    [-1, -1, 1],
    [13, 88, -36],
    [16_128, -64, 16_128],
    [16_639, 319, 16_639],
    [16_384, 0, 16_384],
    [-29_999_983, -37, 29_999_983],
    [29_999_983, 240, -29_999_983],
];

fn check(
    line: &str,
    seed: i64,
    label: &str,
    mut random: impl RandomSource,
    settings: BlendedParameters,
) {
    let mut expected = line.split_ascii_whitespace();
    assert_eq!(expected.next().unwrap(), seed.to_string());
    assert_eq!(expected.next().unwrap(), label);
    let noise = BlendedNoise::new(&mut random, settings).unwrap();
    assert_eq!(expected.next().unwrap(), random.next_long().to_string());
    for [x, y, z] in POINTS {
        let bits = noise.sample(x, y, z).to_bits();
        assert_eq!(
            expected.next().unwrap(),
            format!("{bits:08x}"),
            "{seed} {label} ({x}, {y}, {z})"
        );
    }
    let mut hash = 1_i32;
    for x in 0..5 {
        for z in 0..5 {
            for y in 0..49 {
                let value = noise.sample(16_128 + 4 * x, -64 + 8 * y, 16_128 + 4 * z);
                hash = hash
                    .wrapping_mul(31)
                    .wrapping_add(value.to_bits().cast_signed());
            }
        }
    }
    assert_eq!(
        expected.next().unwrap(),
        hash.to_string(),
        "{seed} {label} grid"
    );
    assert!(expected.next().is_none());
}

#[test]
fn java_blended_samples() {
    let mut lines = include_str!("reference/blended-26.4.txt").lines();
    let legacy = BlendedParameters {
        y_scale: 0.375,
        y_factor: 60.,
        ..SURFACE
    };
    let custom = BlendedParameters {
        xz_scale: 0.555,
        y_scale: 0.019,
        xz_factor: 7.031,
        y_factor: 43.25,
        smear_scale_multiplier: 1.75,
    };
    for seed in [0, -1, 12_345, i64::MIN, i64::MAX] {
        let terrain = Xoroshiro::new(seed)
            .fork_positional()
            .by_name("minecraft:terrain");
        check(lines.next().unwrap(), seed, "surface", terrain, SURFACE);
        check(
            lines.next().unwrap(),
            seed,
            "legacy",
            LegacyRandom::new(seed),
            legacy,
        );
        check(
            lines.next().unwrap(),
            seed,
            "custom",
            Xoroshiro::new(seed),
            custom,
        );
    }
    assert!(lines.next().is_none());
}

#[test]
fn invalid_blend_settings_do_not_advance_the_source() {
    let mut source = Xoroshiro::new(12_345);
    for params in [
        BlendedParameters {
            xz_factor: 0.,
            ..SURFACE
        },
        BlendedParameters {
            y_scale: f64::NAN,
            ..SURFACE
        },
        BlendedParameters {
            smear_scale_multiplier: 8.1,
            ..SURFACE
        },
    ] {
        assert!(BlendedNoise::new(&mut source, params).is_err());
    }
    assert_eq!(source.next_long(), Xoroshiro::new(12_345).next_long());
}
