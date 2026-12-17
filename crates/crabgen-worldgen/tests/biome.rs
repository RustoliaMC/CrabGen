//! Verify both selection paths with 26.4 cached biome resolver sections.

#![cfg(test)]

use crabgen_worldgen::biome::BiomeZoom;
use sha2::{Digest, Sha256};
use std::io::{BufReader, Read};

const VECTORS: &str = include_str!("reference/Biome-26.4.txt");

fn block(section: [i32; 3], index: usize) -> [i32; 3] {
    let [x, y, z] = section.map(|v| v * 16);
    let i = i32::try_from(index).unwrap();
    [x + (i & 15), y + (i >> 8), z + ((i >> 4) & 15)]
}

#[test]
fn full_sections_match_stock_java() {
    assert_eq!(VECTORS.lines().count(), 8);
    for line in VECTORS.lines() {
        let mut fields = line.split_ascii_whitespace();
        let seed = fields.next().unwrap().parse().unwrap();
        let section = std::array::from_fn(|_| fields.next().unwrap().parse::<i32>().unwrap());
        let hex = fields.next().unwrap();
        assert_eq!(hex.len(), 64);
        let expected: [u8; 32] =
            std::array::from_fn(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap());
        let zoom = BiomeZoom::new(seed);

        let [x0, y0, z0] = section.map(|v| v * 4 - 1);
        let id = |[x, y, z]: [i32; 3]| {
            let local = [x - x0, y - y0, z - z0];
            assert!(local.into_iter().all(|v| (0..6).contains(&v)));
            u8::try_from(36 * local[0] + 6 * local[1] + local[2]).unwrap()
        };
        let blocks = zoom.section(section, id);
        assert_eq!(Sha256::digest(blocks).as_slice(), expected, "{line}");
        for (index, selected) in blocks.into_iter().enumerate() {
            let pos = block(section, index);
            assert_eq!(id(zoom.source(pos)), selected, "seed {seed}, {pos:?}");
        }
    }
}

#[test]
fn winner_matches_cached_resolver_for_ties_and_rounding() {
    let zoom = BiomeZoom::new(0);
    assert_eq!(zoom.source([162_633, 53, 25]), [40_657, 13, 6]);
    // Direct BiomeManager would select [43141, 13, 73] here.
    assert_eq!(zoom.source([172_568, 52, 292]), [43_142, 12, 73]);
}

#[test]
fn uniform_grid_reads_each_quart_once() {
    let mut quart = Vec::new();
    let ids = BiomeZoom::new(12345).section([-1, -2, 0], |p| {
        quart.push(p);
        7_u16
    });
    assert_eq!(ids, [7; 4096]);
    let expected: Vec<_> = (-5..=0)
        .flat_map(|x| (-1..=4).flat_map(move |z| (-9..=-4).map(move |y| [x, y, z])))
        .collect();
    assert_eq!(quart, expected);
}

#[test]
fn mixed_cells_resolve_across_chunk_and_height_boundaries() {
    let zoom = BiomeZoom::new(-567);
    let read = |[x, y, z]: [i32; 3]| (x < 0, y.clamp(-16, 79), z < 0);
    for sy in [-4, 19] {
        for cx in [-1, 0] {
            let section = [cx, sy, 0];
            let values = zoom.section(section, read);
            for (index, selected) in values.into_iter().enumerate() {
                let pos = block(section, index);
                assert_eq!(read(zoom.source(pos)), selected, "{pos:?}");
            }
        }
    }
}

#[test]
#[ignore = "requires the local seed-12345 pilot biome IDs described in BIOME.md"]
fn pilot_blocks_sharing_a_source_agree() {
    let path = std::env::var_os("CRABGEN_PILOT_BIOMES").unwrap();
    let file = std::fs::File::open(path).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 512 * 384 * 512);
    let mut input = BufReader::new(file);
    let zoom = BiomeZoom::new(12345);
    // 128 quarts on each horizontal axis plus one at either edge.
    let mut labels = vec![None; 130 * 130 * 96];
    let mut saved = [0; 4096];
    for cz in 1008..1040 {
        for cx in 1008..1040 {
            for sy in -4..20 {
                let section = [cx, sy, cz];
                let sources = zoom.section(section, |[x, y, z]| {
                    // Chunk 1008 begins at quart 4032. Include the padding.
                    let horizontal = (x - 4031) + (z - 4031) * 130;
                    usize::try_from(horizontal + (y.clamp(-16, 79) + 16) * 130 * 130).unwrap()
                });
                input.read_exact(&mut saved).unwrap();
                for (index, source) in sources.into_iter().enumerate() {
                    let label = *labels[source].get_or_insert(saved[index]);
                    assert_eq!(label, saved[index], "block {:?}", block(section, index));
                }
            }
        }
    }
    let selected = labels.iter().flatten().count();
    assert_eq!(selected, 1_600_687);
    let mut biomes: Vec<_> = labels.into_iter().flatten().collect();
    biomes.sort_unstable();
    biomes.dedup();
    assert_eq!(biomes.len(), 8);
}
