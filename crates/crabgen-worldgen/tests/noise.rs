//! Compare exact binary32 samples and parent draw order to the 26.4 JVM.

#![cfg(test)]

use crabgen_worldgen::{
    noise::{
        NoiseError, NoiseParameters, NormalNoise, Normalization, PerlinNoise, SmearedPerlinNoise,
    },
    random::{LegacyRandom, RandomSource, Xoroshiro},
};

const VECTORS: &str = include_str!("reference/noise-26.4.txt");

const POINTS: [[f64; 3]; 10] = [
    [0., 0., 0.],
    [-0.5, 0.0625, 0.75],
    [-1.25, -0.8, 3.1],
    [16_128., -64., 16_128.],
    [16_639., 319., 16_639.],
    [16_384., 0., 16_384.],
    [16_777_216., 19., -16_777_216.],
    [16_777_216_f64.next_down(), 0.15, 1.875],
    [-29_999_983., -37., 29_999_983.],
    [67_108_864.125, -174.15, -67_108_864.875],
];

fn check(line: &str, seed: i64, name: &str, next: i64, sample: impl Fn(f64, f64, f64) -> f32) {
    let mut expected = line.split_ascii_whitespace();
    assert_eq!(expected.next().unwrap(), seed.to_string());
    assert_eq!(expected.next().unwrap(), name);
    assert_eq!(
        expected.next().unwrap(),
        next.to_string(),
        "{seed} {name} parent stream"
    );
    for [x, y, z] in POINTS {
        let actual = sample(x, y, z).to_bits();
        assert_eq!(
            expected.next().unwrap(),
            format!("{actual:08x}"),
            "{seed} {name} ({x}, {y}, {z})"
        );
    }
    assert!(expected.next().is_none());
}

fn sparse() -> NoiseParameters<'static> {
    NoiseParameters {
        base_octave: -8,
        octave_count: 6,
        base_amplitude: 0.9375,
        amplitude_modifiers: &[2., 0., 1., 1., 0.125, 1.],
        ..Default::default()
    }
}

#[test]
fn scalar_noise_matches_java() {
    let mut lines = VECTORS.lines();
    for seed in [0, -1, 12_345, i64::MIN, i64::MAX] {
        let mut source = Xoroshiro::new(seed);
        let mut legacy = LegacyRandom::new(seed);
        let mut verify = |name, next, noise: &PerlinNoise| {
            check(lines.next().unwrap(), seed, name, next, |x, y, z| {
                noise.sample(x, y, z)
            });
        };
        let modern = PerlinNoise::new(&mut source).unwrap();
        verify("perlin", source.next_long(), &modern);
        let old = PerlinNoise::new(&mut legacy).unwrap();
        verify("perlin_legacy", legacy.next_long(), &old);

        for (name, scale) in [("smeared", 0.125), ("smeared_small", 0.000_034)] {
            let noise = SmearedPerlinNoise::new(&mut source, scale).unwrap();
            check(
                lines.next().unwrap(),
                seed,
                name,
                source.next_long(),
                |x, y, z| noise.sample(x, y, z),
            );
        }

        let mut verify = |name, next, noise: &NormalNoise| {
            check(lines.next().unwrap(), seed, name, next, |x, y, z| {
                noise.sample(x, y, z)
            });
        };
        let pair = NoiseParameters {
            base_octave: -7,
            octave_count: 2,
            base_amplitude: 0.875,
            ..Default::default()
        };
        let disabled = NoiseParameters {
            normalize: Normalization::Disabled,
            ..sparse()
        };
        let old = NoiseParameters {
            normalize: Normalization::Legacy,
            ..sparse()
        };
        for (name, params) in [
            ("default", NoiseParameters::default()),
            ("pair", pair),
            ("sparse", sparse()),
            ("disabled", disabled),
            ("legacy", old),
        ] {
            let noise = NormalNoise::new(&mut source, params).unwrap();
            verify(name, source.next_long(), &noise);
        }
        let nether = NormalNoise::legacy_nether(&mut legacy, sparse()).unwrap();
        verify("nether", legacy.next_long(), &nether);
        let parity = NormalNoise::parity(&mut source, -4, &[0., 2., 1., 0., 0.25]).unwrap();
        verify("parity", source.next_long(), &parity);
        let muted = NormalNoise::parity(&mut source, -2, &[0., 0.]).unwrap();
        verify("muted", source.next_long(), &muted);
    }
    assert!(lines.next().is_none());
}

#[test]
fn invalid_noise_parameters_do_not_consume_randomness() {
    let mut source = Xoroshiro::new(42);
    for profile in [
        NoiseParameters {
            base_octave: i32::MIN,
            ..sparse()
        },
        NoiseParameters {
            octave_count: 0,
            ..sparse()
        },
        NoiseParameters {
            octave_count: 33,
            ..sparse()
        },
        NoiseParameters {
            base_amplitude: f64::NAN,
            ..sparse()
        },
        NoiseParameters {
            amplitude_modifiers: &[1.],
            ..sparse()
        },
        NoiseParameters {
            amplitude_modifiers: &[f64::INFINITY],
            ..Default::default()
        },
    ] {
        assert!(NormalNoise::new(&mut source, profile).is_err());
    }
    let positive = NoiseParameters {
        base_octave: 1,
        ..NoiseParameters::default()
    };
    assert_eq!(
        NormalNoise::legacy_nether(&mut source, positive).unwrap_err(),
        NoiseError::PositiveLegacyOctave
    );
    assert!(NormalNoise::parity(&mut source, 0, &[]).is_err());
    assert!(SmearedPerlinNoise::new(&mut source, -1.0).is_err());
    assert_eq!(source.next_long(), Xoroshiro::new(42).next_long());
}
