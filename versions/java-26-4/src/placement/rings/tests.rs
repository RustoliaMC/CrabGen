//! Stronghold ring controls, search ordering and complete Java comparisons.

use super::*;
use crate::placement::Placements;
use crabgen_data::DataPack;
use std::collections::BTreeSet;

fn stock() -> Rings {
    Rings {
        count: 128,
        distance: 32,
        spread: 3,
        preferred_biomes: BTreeSet::new(),
    }
}

#[test]
fn initial_positions_match_the_java_ocean_control() {
    let points = stock().origins(12_345).unwrap();
    assert_eq!(points.len(), 128);
    for (index, expected) in [
        (0, [-105, 124]),
        (1, [-39, -107]),
        (2, [114, 21]),
        (3, [293, 0]),
        (8, [144, -249]),
        (9, [437, 329]),
        (18, [487, 8]),
        (45, [926, -111]),
        (66, [1040, 347]),
        (91, [-235, 1286]),
        (119, [-1217, -861]),
        (120, [-469, -1382]),
        (126, [-448, 1441]),
        (127, [-1163, 868]),
    ] {
        assert_eq!(points[index].chunk, expected);
    }
}

#[test]
fn horizontal_search_includes_both_edges_and_visits_x_first() {
    let origin = || Origin {
        chunk: [-1, 1],
        random: LegacyRandom::new(0),
    };
    let mut samples = Vec::new();
    let result = origin()
        .relocate(|point| {
            samples.push(point);
            false
        })
        .unwrap();
    assert_eq!(result, [-1, 1]);
    assert_eq!(samples.len(), 57 * 57);
    assert_eq!(samples[0], [-120, 0, -88]);
    assert_eq!(samples[1], [-116, 0, -88]);
    assert_eq!(samples[57], [-120, 0, -84]);
    assert_eq!(samples.last(), Some(&[104, 0, 136]));
    assert_eq!(origin().relocate(|p| p == samples[0]).unwrap(), [-8, -6]);
    assert_eq!(origin().relocate(|p| p == [104, 0, 136]).unwrap(), [6, 8]);
}

#[test]
fn half_ties_round_to_the_larger_chunk() {
    assert_eq!(round_chunk(-1.5), -1);
    assert_eq!(round_chunk(1.5), 2);
    assert_eq!(round_chunk(0.5_f64.next_down()), 0);
}

#[test]
fn invalid_settings_do_not_allocate_or_draw() {
    for rings in [
        Rings {
            count: i32::MAX,
            ..stock()
        },
        Rings {
            spread: 0,
            ..stock()
        },
        Rings {
            distance: -1,
            ..stock()
        },
    ] {
        assert!(matches!(rings.origins(0), Err(Error::Field(_))));
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA with reports and CRABGEN_RINGS from RingVectors.java"]
fn stock_rings() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let transcript = std::fs::read_to_string(std::env::var_os("CRABGEN_RINGS").unwrap()).unwrap();
    let mut rows = transcript.lines();
    let placements = Placements::overworld(&data).unwrap();
    let rings = placements.strongholds();
    let mut differences = 0;
    for seed in [12_345, 0, -1, i64::MIN, i64::MAX] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let positions = rings.positions(seed, &biomes).unwrap();
        let initial = rings.origins(seed).unwrap();
        assert_eq!(positions.len(), 128);
        for (index, (&chunk, origin)) in positions.iter().zip(&initial).enumerate() {
            let mut cols = rows.next().unwrap().split_ascii_whitespace();
            assert_eq!(cols.next().unwrap().parse::<i64>().unwrap(), seed);
            assert_eq!(cols.next().unwrap().parse::<usize>().unwrap(), index);
            let start = std::array::from_fn(|_| cols.next().unwrap().parse::<i32>().unwrap());
            let expected = std::array::from_fn(|_| cols.next().unwrap().parse::<i32>().unwrap());
            assert!(cols.next().is_none());
            assert_eq!(origin.chunk, start, "layout seed={seed} index={index}");
            if chunk != expected {
                eprintln!(
                    "seed={seed} index={index} origin={start:?} Java={expected:?} Rust={chunk:?}"
                );
                differences += 1;
            }
        }
    }
    assert!(rows.next().is_none());
    assert_eq!(differences, 0);
}
