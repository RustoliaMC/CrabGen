//! Compare original parameter row indices against the 26.4 JVM.

#![cfg(test)]

use crabgen_worldgen::climate::{Error, Parameters, Resolver, quantize};

const VECTORS: &str = include_str!("reference/Climate-26.4.txt");

fn row(index: i32) -> Parameters {
    let axes = std::array::from_fn(|axis| {
        let axis = i32::try_from(axis).unwrap();
        let scaled = (index * (axis + 4) + index / (axis + 2)) % 17 - 8;
        let low = f32::from(i16::try_from(scaled).unwrap()) / 8.0;
        let width = f32::from(i16::try_from((index + axis) % 4).unwrap()) / 7.0;
        [low, low + width]
    });
    Parameters::new(axes, f32::from(i16::try_from(index % 5).unwrap()) / 16.0).unwrap()
}

#[test]
fn tree_boundaries_match_java() {
    let mut cases = VECTORS.lines();
    for count in [1, 2, 5, 19, 20, 37, 361, 362, 6859, 6860] {
        let mut expected = cases.next().unwrap().split_ascii_whitespace();
        assert_eq!(expected.next().unwrap(), count.to_string());
        let resolver = Resolver::new((0..count).map(row).collect()).unwrap();
        let mut cursor = resolver.cursor();
        for i in 0..128 {
            let point = std::array::from_fn(|axis| {
                let scaled = (i * (11 + 5 * axis) + i / 9) % 21;
                (f32::from(u8::try_from(scaled).unwrap()) - 10.0) / 8.0
            });
            let value = expected.next().unwrap().parse::<usize>().unwrap();
            assert_eq!(cursor.sample(point), value, "count {count}, query {i}");
        }
        assert!(expected.next().is_none());
    }
    assert!(cases.next().unwrap().starts_with("order "));
    assert!(cases.next().unwrap().starts_with("ties "));
    assert!(cases.next().is_none());
}

#[test]
fn equal_distances_preserve_java_tree_order() {
    let mut expected = VECTORS
        .lines()
        .find_map(|line| line.strip_prefix("order "))
        .unwrap()
        .split_ascii_whitespace();
    for count in [19, 20, 360, 361, 362, 6859, 6860] {
        let rows = (0..count)
            .map(|i| {
                let axes = std::array::from_fn(|axis| {
                    let value = (i * (axis + 4) + i / (axis + 2) + 17) % 31;
                    let extent = 0.5 + f32::from(u8::try_from(value).unwrap()) / 32.0;
                    if i & (1 << axis) == 0 {
                        [-extent, -0.25]
                    } else {
                        [0.250_15, extent]
                    }
                });
                Parameters::new(axes, 0.0).unwrap()
            })
            .collect();
        let resolver = Resolver::new(rows).unwrap();
        let index = expected.next().unwrap().parse::<usize>().unwrap();
        assert_eq!(resolver.sample([0.0; 6]), index, "{count} rows");
    }
    assert!(expected.next().is_none());
}

#[test]
fn ordered_ties_are_local_to_one_cursor() {
    let table = [[-0.5, -0.25], [0.250_15, 0.5]].map(|span| {
        let mut axes = [[0.0; 2]; 6];
        axes[0] = span;
        Parameters::new(axes, 0.0).unwrap()
    });
    let resolver = Resolver::new(table.into()).unwrap();
    let mut cursor = resolver.cursor();
    let mut expected = VECTORS
        .lines()
        .last()
        .unwrap()
        .split_ascii_whitespace()
        .skip(1);
    for value in [0.0, 0.4, 0.0, -0.4, 0.0] {
        let mut point = [0.0; 6];
        point[0] = value;
        assert_eq!(cursor.sample(point).to_string(), expected.next().unwrap());
        assert_eq!(resolver.sample([0.0; 6]), 0);
    }
    assert!(expected.next().is_none());
    assert_eq!(cursor.sample([0.4; 6]), 1);
    assert_eq!(cursor.sample([0.; 6]), 1);
    cursor.reset();
    assert_eq!(cursor.sample([0.; 6]), 0);
}

#[test]
fn parameters_validate_before_quantizing() {
    assert_eq!(quantize(-0.000_099), 0);
    assert_eq!(quantize(-0.250_15), -2501);
    assert_eq!(quantize(0.250_1), 2500);
    assert_eq!(quantize(f32::NAN), 0);
    assert!(matches!(Resolver::new(vec![]), Err(Error::Empty)));
    for bad in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        assert_eq!(Parameters::new([[0.0; 2]; 6], bad), Err(Error::Offset));
    }
    for pair in [
        [1.0, 0.999_999],
        [-3.0, -2.0],
        [f32::NAN, 1.0],
        [1.0, f32::INFINITY],
    ] {
        let mut axes = [[-2.0, 2.0]; 6];
        axes[4] = pair;
        assert_eq!(Parameters::new(axes, 0.0), Err(Error::Axis(4)));
    }
}

/// Compare native preset lookups with the rows read from generated reports.
/// See CLIMATE.md for the offline conversion and JVM command.
#[test]
#[ignore = "requires local 26.4 calibration tables and JVM vectors"]
fn stock_reports_match_java() {
    let path = std::path::PathBuf::from(std::env::var_os("CRABGEN_CLIMATE").unwrap());
    for (name, count) in [("overworld", 7595), ("nether", 5)] {
        let rows = std::fs::read_to_string(path.join(format!("{name}.rows"))).unwrap();
        let table = rows
            .lines()
            .map(|line| {
                let mut values = line
                    .split_ascii_whitespace()
                    .map(|v| v.parse::<f32>().unwrap());
                let axes =
                    std::array::from_fn(|_| [values.next().unwrap(), values.next().unwrap()]);
                let offset = values.next().unwrap();
                assert!(values.next().is_none());
                Parameters::new(axes, offset).unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(table.len(), count);
        let resolver = Resolver::new(table).unwrap();
        let mut cursor = resolver.cursor();
        let cases = std::fs::read_to_string(path.join(format!("{name}.txt"))).unwrap();
        assert_eq!(cases.lines().count(), 32_768);
        for (i, line) in cases.lines().enumerate() {
            let mut fields = line.split_ascii_whitespace();
            let point = std::array::from_fn(|_| {
                let bits = fields.next().unwrap().parse::<i32>().unwrap();
                f32::from_bits(bits.cast_unsigned())
            });
            let expected = fields.next().unwrap().parse::<usize>().unwrap();
            assert_eq!(cursor.sample(point), expected, "{name} {i} at {point:?}");
            assert!(fields.next().is_none());
        }
    }
}
