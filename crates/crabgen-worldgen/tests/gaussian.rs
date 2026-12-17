//! Numeric checks for the counted wrapper's polar Gaussian cache.

use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

fn samples() -> impl Iterator<Item = (f64, i32)> {
    let mut random = WorldgenRandom::new(Xoroshiro::new(12_345));
    (0..100_000).map(move |index| {
        if index == 1 {
            random.set_feature_seed(-37, 6, 3);
        }
        (random.next_gaussian(), random.count())
    })
}

#[test]
fn first_pairs_retain_spare_across_feature_reseed() {
    // First eight rows from tests/reference/GaussianVectors.java.
    let expected = [
        (0x3fd4_99ce_453d_0f1a, 4),
        (0xbff7_ad76_3c45_74c6, 4),
        (0xbfd6_9bf2_a955_30a2, 8),
        (0xbfee_712a_b19a_9587, 8),
        (0x4000_db3a_9ca9_33fe, 12),
        (0x3ff2_1f1f_f28b_b66d, 12),
        (0xbfa6_2a83_4770_30e4, 16),
        (0x3fdd_d28b_0635_94f6, 16),
    ];
    for ((value, count), pair) in samples().zip(expected) {
        assert_eq!((value.to_bits(), count), pair);
    }
}

#[test]
#[ignore = "requires CRABGEN_GAUSSIAN from GaussianVectors.java"]
#[expect(
    clippy::cast_possible_truncation,
    reason = "26.4 normal provider rounds to float"
)]
fn stock_normal_rounding() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::read(std::env::var_os("CRABGEN_GAUSSIAN").ok_or("missing probe path")?)?;
    assert_eq!(file.len(), 12 * 100_000);
    let mut differences = 0;
    let mut max_ulps = 0;
    let mut first = None;
    for (index, ((value, count), row)) in samples().zip(file.as_chunks::<12>().0).enumerate() {
        let java = f64::from_be_bytes(row[..8].try_into()?);
        let draws = i32::from_be_bytes(row[8..].try_into()?);
        let ulps = java.to_bits().abs_diff(value.to_bits());
        max_ulps = max_ulps.max(ulps);
        if ulps != 0 {
            differences += 1;
            first.get_or_insert((index, java.to_bits(), value.to_bits()));
        }
        assert_eq!(draws, count);
        assert_eq!((java as f32).to_bits(), (value as f32).to_bits());
    }
    eprintln!("{differences} differing f64 samples, maximum distance {max_ulps} ULP");
    if let Some((index, java, rust)) = first {
        eprintln!("first difference at {index}, Java {java:016x}, Rust {rust:016x}");
    }
    if std::env::var_os("CRABGEN_REQUIRE_EXACT_GAUSSIAN").is_some() {
        assert_eq!(differences, 0, "raw Gaussian double parity");
    }
    Ok(())
}
