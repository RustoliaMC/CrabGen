//! Exact stock placement cases and an optional registry-wide replay.

use super::*;
use crabgen_data::DataPack;
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

fn village_grid() -> Grid {
    Grid {
        spacing: 34,
        separation: 8,
        salt: 10_387_312,
        spread: Spread::Linear,
    }
}

#[test]
fn linear_cells_floor_negative_coordinates() {
    let grid = village_grid();
    for (query, expected) in [
        ([-1, -1], [-22, -32]),
        ([-34, 34], [-26, 34]),
        ([34, -34], [57, -27]),
        ([-1_875_000, 1_874_999], [-1_875_027, 1_875_005]),
    ] {
        assert_eq!(grid.position(12_345, grid.cell(query)).unwrap(), expected);
        assert_eq!(grid.cell(expected), grid.cell(query));
    }
}

#[test]
fn triangular_draws_both_offsets_for_x_before_z() {
    let grid = Grid {
        spacing: 80,
        separation: 20,
        salt: 10_387_319,
        spread: Spread::Triangular,
    };
    assert_eq!(grid.position(i64::MIN, [-1, -1]).unwrap(), [-70, -52]);
    assert_eq!(grid.position(i64::MIN, [1, -1]).unwrap(), [117, -62]);
}

#[test]
fn frequency_reducers_accept_and_reject_known_chunks() {
    for (reducer, yes, no) in [
        (Reducer::Outposts(5), [5, 2], [-17, -17]),
        (Reducer::Treasure(0.01), [1_874_999, -1_875_000], [0, 0]),
        (Reducer::Mineshafts(0.004), [1_154_580, -205_767], [0, 0]),
    ] {
        assert!(reducer.allows(12_345, yes).unwrap());
        assert!(!reducer.allows(12_345, no).unwrap());
    }
}

#[test]
fn exclusion_tests_inclusive_square_even_at_negative_cell_edges() {
    let grid = village_grid();
    let zone = Exclusion { grid, radius: 10 };
    // The selected village is exactly ten chunks away on both axes.
    assert!(!zone.clear(12_345, [-12, -22]).unwrap());
    for x in (-63..=63).step_by(7) {
        for z in (-63..=63).step_by(9) {
            let permitted = (x - 10..=x + 10).all(|cx| {
                (z - 10..=z + 10)
                    .all(|cz| grid.position(12_345, grid.cell([cx, cz])).unwrap() != [cx, cz])
            });
            assert_eq!(zone.clear(12_345, [x, z]).unwrap(), permitted);
        }
    }
    assert!(matches!(
        zone.clear(0, [i32::MIN, 1]),
        Err(Error::Coordinate(_))
    ));
}

fn compare_spread(set: &RandomSpread, seed: i64, mut row: std::str::SplitWhitespace<'_>) {
    let query = std::array::from_fn(|_| row.next().unwrap().parse().unwrap());
    let position = std::array::from_fn(|_| row.next().unwrap().parse().unwrap());
    let [
        frequency_allowed,
        exclusion_allowed,
        target_allowed,
        query_allowed,
    ] = std::array::from_fn(|_| row.next().unwrap().parse::<bool>().unwrap());
    assert!(row.next().is_none());
    let result = set.candidate(seed, query).unwrap();
    assert_eq!(
        result,
        Candidate {
            position,
            frequency_allowed,
            exclusion_allowed
        },
        "{} seed={seed} query={query:?}",
        set.id()
    );
    assert_eq!(result.allowed(), target_allowed);
    assert_eq!(set.accepts(seed, position).unwrap(), target_allowed);
    assert_eq!(set.accepts(seed, query).unwrap(), query_allowed);
}

#[test]
#[ignore = "requires pinned 26.4 CRABGEN_DATA and CRABGEN_PLACEMENT from PlacementVectors.java"]
fn stock_placement() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let input = File::open(std::env::var_os("CRABGEN_PLACEMENT").unwrap()).unwrap();
    let mut groups = BTreeSet::new();
    let mut rows = 0;
    let mut ring_rows = 0;
    for line in BufReader::new(input).lines() {
        let line = line.unwrap();
        let mut row = line.split_whitespace();
        let kind = row.next().unwrap();
        let seed = row.next().unwrap().parse::<i64>().unwrap();
        let name = row.next().unwrap();
        if kind == "rings" {
            assert_eq!(name, "minecraft:strongholds");
            let rings = placements.strongholds();
            for value in [rings.count, rings.distance, rings.spread] {
                assert_eq!(row.next().unwrap(), value.to_string());
            }
            assert_eq!(
                row.next().unwrap(),
                rings.preferred_biomes.len().to_string()
            );
            assert!(row.next().is_none());
            ring_rows += 1;
        } else {
            assert_eq!(kind, "spread");
            groups.insert((seed, name.to_owned()));
            compare_spread(placements.get(name).unwrap(), seed, row);
            rows += 1;
        }
    }
    assert_eq!(rows, 35_410);
    assert_eq!(ring_rows, 5);
    assert_eq!(groups.len(), 5 * 17);
    assert_eq!(placements.random_spread().len(), 17);
}
