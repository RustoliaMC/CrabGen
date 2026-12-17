//! Optional direct verification using a locally prepared 26.4 transcript.

#![cfg(test)]

use crabgen_worldgen::{
    noise::{NoiseParameters, NormalNoise},
    random::{PositionalRandom, RandomSource, Xoroshiro},
};
use std::collections::BTreeSet;

#[test]
#[ignore = "requires local game noise parameters from StockNoise.java, see NOISE.md"]
fn stock_noise_registry() {
    let path = std::env::var_os("CRABGEN_STOCK_NOISE").expect("set CRABGEN_STOCK_NOISE");
    let reference = std::fs::read_to_string(path).unwrap();
    let key = Xoroshiro::new(12_345).fork_positional();
    let mut names = BTreeSet::new();
    for line in reference.lines() {
        let mut words = line.split_ascii_whitespace();
        let name = words.next().unwrap();
        assert!(names.insert(name));
        let base_octave = words.next().unwrap().parse().unwrap();
        let octave_count = words.next().unwrap().parse().unwrap();
        let base_amplitude = words.next().unwrap().parse().unwrap();
        let count: u8 = words.next().unwrap().parse().unwrap();
        let modifiers: Vec<f64> = (0..count)
            .map(|_| words.next().unwrap().parse().unwrap())
            .collect();
        let params = NoiseParameters {
            base_octave,
            octave_count,
            base_amplitude,
            amplitude_modifiers: &modifiers,
            ..Default::default()
        };
        let sampler = NormalNoise::new(&mut key.by_name(name), params).unwrap();
        for i in 0..128 {
            let value = sampler.sample(
                f64::from(16_128 + i * 4),
                f64::from(-64 + i * 3),
                f64::from(16_639 - i * 4),
            );
            assert_eq!(
                words.next().unwrap(),
                format!("{:08x}", value.to_bits()),
                "{name} sample {i}"
            );
        }
        assert!(words.next().is_none());
    }
    assert_eq!(names.len(), 65);
}
