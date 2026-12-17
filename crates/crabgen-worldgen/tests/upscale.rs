//! Compare linear upscaling with Java Edition 26.4 at explicit block positions.

#![cfg(test)]

use crabgen_worldgen::{
    noise::{BlendedNoise, BlendedParameters},
    random::{PositionalRandom, RandomSource, Xoroshiro},
    upscale::{Grid, InvalidCellSize},
};

#[test]
fn java_upscaled_terrain() {
    let mut terrain = Xoroshiro::new(12_345)
        .fork_positional()
        .by_name("minecraft:terrain");
    let source = BlendedNoise::new(
        &mut terrain,
        BlendedParameters {
            xz_scale: 0.25,
            y_scale: 0.125,
            xz_factor: 80.,
            y_factor: 160.,
            smear_scale_multiplier: 8.,
        },
    )
    .unwrap();
    let grids = [[4, 8, 4], [16, 1, 16], [3, 7, 11]].map(|sizes| Grid::new(sizes).unwrap());
    let mut count = 0;
    let mut differences = [0; 3];
    for line in include_str!("reference/upscale-26.4.txt").lines() {
        let mut row = line.split_ascii_whitespace();
        let [x, y, z] = std::array::from_fn(|_| row.next().unwrap().parse().unwrap());
        let eval = |u, v, w| source.sample(u, v, w);
        let scalar = grids.map(|grid| grid.sample(x, y, z, eval).to_bits());
        let volume = grids.map(|grid| grid.sample_in_volume(x, y, z, eval).to_bits());
        for (path, samples) in [("scalar", scalar), ("volume", volume)] {
            for (grid, actual) in grids.into_iter().zip(samples) {
                assert_eq!(
                    format!("{actual:08x}"),
                    row.next().unwrap(),
                    "{path} {grid:?} at ({x}, {y}, {z})"
                );
                count += 1;
            }
        }
        for (i, difference) in differences.iter_mut().enumerate() {
            *difference += usize::from(scalar[i] != volume[i]);
        }
        assert!(row.next().is_none());
    }
    assert_eq!(count, 90);
    assert_eq!(differences, [4, 2, 3]);
}

#[test]
fn volume_never_fetches_a_neighbor_on_a_unit_axis() {
    for sizes in [[1, 8, 4], [16, 1, 16], [4, 4, 1], [1, 1, 1]] {
        let grid = Grid::new(sizes).unwrap();
        assert_eq!(grid.sizes(), sizes);
        let mut calls = 0;
        let value = grid.sample_in_volume(-1, 319, 15, |x, y, z| {
            for (size, (corner, block)) in sizes.into_iter().zip([(x, -1), (y, 319), (z, 15)]) {
                if size == 1 {
                    assert_eq!(corner, block);
                } else {
                    assert_eq!(corner.rem_euclid(size), 0);
                }
            }
            calls += 1;
            1.0
        });
        assert_eq!(value.to_bits(), 1.0_f32.to_bits());
        assert_eq!(calls, 1 << sizes.into_iter().filter(|&s| s > 1).count());
    }
}

#[test]
fn exact_vertex_is_sampled_once_and_retains_signed_zero() {
    let grid = Grid::new([4, 8, 4]).unwrap();
    let mut calls = Vec::new();
    let result = grid.sample(-4, 8, -32, |x, y, z| {
        calls.push((x, y, z));
        -0.0
    });
    assert_eq!(calls, [(-4, 8, -32)]);
    assert_eq!(result.to_bits(), (-0.0_f32).to_bits());
}

#[test]
fn partial_alignment_still_visits_all_eight_corners_in_volume_order() {
    let grid = Grid::new([16, 1, 16]).unwrap();
    let mut calls = Vec::new();
    let result = grid.sample(-1, 30, 16, |x, y, z| {
        calls.push((x, y, z));
        if x == 0 { 16.0 } else { 0.0 }
    });
    assert_eq!(
        calls,
        [
            (-16, 30, 16),
            (-16, 31, 16),
            (-16, 30, 32),
            (-16, 31, 32),
            (0, 30, 16),
            (0, 31, 16),
            (0, 30, 32),
            (0, 31, 32)
        ]
    );
    assert_eq!(result.to_bits(), 15.0_f32.to_bits());
}

#[test]
fn corner_coordinates_wrap_at_java_int_limits() {
    let grid = Grid::new([3, 8, 64]).unwrap();
    let mut corners = Vec::new();
    let value = grid.sample(i32::MIN, 1, i32::MAX, |x, y, z| {
        corners.push((x, y, z));
        1.0
    });
    assert_eq!(corners[0], (i32::MAX, 0, i32::MAX - 63));
    assert_eq!(corners[7], (i32::MIN + 2, 8, i32::MIN));
    assert_eq!(value.to_bits(), 1.0_f32.to_bits());
}

#[test]
fn vertical_cache_matches_independent_volume_evaluation_at_every_offset() {
    let eval = |x: i32, y: i32, z: i32| {
        let hash = x.wrapping_mul(13_381).wrapping_add(y).wrapping_mul(7411) ^ z;
        f32::from_bits((hash.cast_unsigned() & 0x807f_ffff) | 0x3f00_0000)
    };
    for sizes in [[4, 8, 4], [16, 1, 16], [3, 7, 11], [1, 64, 1]] {
        let grid = Grid::new(sizes).unwrap();
        for [x, y, z] in [[-1, -59, -17], [0, 0, 0], [12, 319, 21], [-513, -8, 34]] {
            let (value, line) = grid.vertical_cell([x, y, z], eval);
            assert_eq!(
                value.to_bits(),
                grid.sample_in_volume(x, y, z, eval).to_bits()
            );
            let bottom = y - y.rem_euclid(sizes[1]);
            for height in (bottom..bottom + sizes[1]).rev() {
                let expected = grid.sample_in_volume(x, height, z, eval);
                assert_eq!(
                    line.get([x, height, z]).unwrap().to_bits(),
                    expected.to_bits()
                );
            }
            for outside in [
                [x, bottom - 1, z],
                [x, bottom + sizes[1], z],
                [x + 1, y, z],
                [x, y, z - 1],
            ] {
                assert!(line.get(outside).is_none());
            }
        }
    }
}

#[test]
fn vertical_unit_cells_preserve_negative_zero() {
    let grid = Grid::new([1, 1, 1]).unwrap();
    let at = [1, 2, 3];
    let (value, line) = grid.vertical_cell(at, |_, _, _| -0.0);
    assert_eq!(value.to_bits(), (-0.0_f32).to_bits());
    assert_eq!(line.get(at).unwrap().to_bits(), value.to_bits());
}

#[test]
fn validates_all_lengths_before_sampling() {
    assert!(Grid::new([1, 64, 1]).is_ok());
    for (sizes, axis, size) in [
        ([0, 1, 1], 'x', 0),
        ([1, -5, 1], 'y', -5),
        ([1, 1, 65], 'z', 65),
    ] {
        assert_eq!(Grid::new(sizes), Err(InvalidCellSize { axis, size }));
    }
}
