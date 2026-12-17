//! Compare the shared terrain worker with stock Java 26.3 before decoration.
//! See docs/project/terrain-26.3.md for capture and replay commands.

#![cfg(test)]

#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;
#[path = "live_terrain/structures.rs"]
mod structures;

use crabgen_data::DataPack;
use crabgen_worldgen::{
    biomes::{BiomeId, BiomeSampler},
    heightmaps::{Heightmaps, Kind, Rules, VOLUME},
    terrain::{Chunk, Terrain},
};
use std::{collections::BTreeMap, env, path::PathBuf};

fn input(name: &str) -> PathBuf {
    let path = PathBuf::from(
        env::var_os(name).unwrap_or_else(|| panic!("Set {name} for opt-in stock terrain tests")),
    );
    assert!(path.is_absolute(), "Expected an absolute path for {name}");
    path
}

#[derive(Debug, Default)]
struct Differences {
    count: usize,
    first: String,
}

#[derive(Debug, Default)]
struct Comparison {
    mismatches: BTreeMap<&'static str, Differences>,
    transitions: BTreeMap<(u16, u16), usize>,
    flagged: BTreeMap<(u16, u8, u16, u8), usize>,
    marks: usize,
    unique: usize,
    marked_sections: usize,
}

fn coordinates([x, z]: [i32; 2], index: usize, width: i32) -> [i32; 3] {
    let i = i32::try_from(index).unwrap();
    [
        width * x + i % width,
        i / (width * width) - 4 * width,
        width * z + i / width % width,
    ]
}

impl Comparison {
    fn record(&mut self, key: &'static str, describe: impl FnOnce() -> String) {
        let diff = self.mismatches.entry(key).or_default();
        if diff.count == 0 {
            diff.first = describe();
        }
        diff.count += 1;
    }

    fn blocks(&mut self, chunk: &Chunk, expected: &stock::Expected) {
        let pos = chunk.position;
        assert_eq!(chunk.blocks.len(), VOLUME);
        assert_eq!(chunk.updates.len(), VOLUME);
        for (i, (&state, &raw)) in chunk.blocks.iter().zip(&expected.blocks).enumerate() {
            if state.get() != raw {
                *self.transitions.entry((raw, state.get())).or_default() += 1;
                self.record("blocks", || {
                    format!(
                        "chunk {pos:?}, block {:?}, stock {raw}, Rust {}",
                        coordinates(pos, i, 16),
                        state.get()
                    )
                });
            }
            let actual = u8::from(chunk.updates[i]);
            let flag = expected.flags[i];
            if actual != flag {
                *self
                    .flagged
                    .entry((raw, flag, state.get(), actual))
                    .or_default() += 1;
                self.record("flags", || {
                    format!(
                        "chunk {pos:?}, block {:?}, stock {flag}, Rust {actual}",
                        coordinates(pos, i, 16)
                    )
                });
            }
            self.unique += usize::from(flag);
        }
    }

    fn ordered(&mut self, pos: [i32; 2], actual: &stock::Marks, expected: &stock::Expected) {
        for (section, (rust, java)) in (-4..20).zip(actual.iter().zip(&expected.marks)) {
            if rust != java {
                self.record("ordered_sections",||{
                    let index=rust.iter().zip(java).position(|(a,b)|a!=b)
                        .unwrap_or_else(||rust.len().min(java.len()));
                    let wanted=java.get(index);
                    let got=rust.get(index);
                    format!("chunk {pos:?}, section {section}, event {index}, stock {wanted:?}, Rust {got:?}")
                });
            }
        }
        self.marks += expected.marks.iter().map(Vec::len).sum::<usize>();
        self.marked_sections += expected.marks.iter().filter(|row| !row.is_empty()).count();
    }

    fn biomes(
        &mut self,
        chunk: &Chunk,
        expected: &stock::Expected,
        table: &[Option<BiomeId>],
        sampler: &mut BiomeSampler<'_>,
    ) {
        let [x, z] = chunk.position;
        assert_eq!(chunk.biomes.len(), VOLUME);
        let quarts: Vec<_> = (-4..20)
            .flat_map(|y| sampler.noise_section([x, y, z]).unwrap())
            .collect();
        for (kind, width, actual, reference) in [
            ("quarts", 4, &quarts, &expected.quarts),
            ("zoom", 16, &chunk.biomes, &expected.zoom),
        ] {
            assert_eq!(actual.len(), reference.len());
            for (i, (&id, &number)) in actual.iter().zip(reference).enumerate() {
                let stock_id = table[usize::from(number)];
                if Some(id) != stock_id {
                    self.record(kind, || {
                        let at = coordinates([x,z], i, width);
                        format!("chunk [{x},{z}], {kind} {at:?}, stock {number} ({stock_id:?}), Rust {id:?}")
                    });
                }
            }
        }
    }

    fn heights(&mut self, chunk: &Chunk, maps: &Heightmaps, expected: &stock::Expected) {
        let layers = [
            ("WORLD_SURFACE_WG", Kind::WorldSurface),
            ("OCEAN_FLOOR_WG", Kind::OceanFloor),
            ("WORLD_SURFACE", Kind::WorldSurface),
            ("OCEAN_FLOOR", Kind::OceanFloor),
            ("MOTION_BLOCKING", Kind::MotionBlocking),
            ("MOTION_BLOCKING_NO_LEAVES", Kind::MotionBlockingNoLeaves),
        ];
        for ((key, kind), reference) in layers.into_iter().zip(&expected.heights) {
            for (i, (&height, &word)) in maps.get(kind).relative().iter().zip(reference).enumerate()
            {
                let found = i32::from(height) - 64;
                let stock_y = i32::from(word.cast_signed());
                assert!((-64..=320).contains(&stock_y));
                if found != stock_y {
                    self.record(key, || {
                        format!(
                            "chunk {:?}, local ({},{}), stock {stock_y}, Rust {found}",
                            chunk.position,
                            i % 16,
                            i / 16
                        )
                    });
                }
            }
        }
    }
}

fn compare(case: &str, seed: i64, start: i32, side: i32) {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    assert_eq!(pack.data_version(), 5023);
    let directory = input("CRABGEN_TERRAIN_263");
    let source = Terrain::overworld(&pack, seed).unwrap();
    assert!(source.blocks().is_for(&pack));
    stock::check_blocks(&directory, source.blocks());
    let table = stock::biome_table(&directory, &pack, source.biomes());
    let rules = Rules::load(&pack, source.blocks()).unwrap();
    let mut worker = source.worker();
    let mut sampler = source.biomes().sampler();
    let mut streams = stock::Streams::open(&directory, case, side * side);
    let mut comparison = Comparison::default();
    for z in start..start + side {
        for x in start..start + side {
            let pos = [x, z];
            let expected = streams.next(seed, pos);
            let (chunk, marks) = worker.with_updates(pos, None).unwrap();
            comparison.ordered(pos, &marks, &expected);
            assert_eq!(chunk.position, pos);
            comparison.blocks(&chunk, &expected);
            comparison.biomes(&chunk, &expected, &table, &mut sampler);
            let maps = rules.compute(&chunk.blocks).unwrap();
            comparison.heights(&chunk, &maps, &expected);
        }
    }
    streams.finish();
    eprintln!(
        "{case}, seed {seed}, {} chunks: {comparison:?}",
        side * side
    );
    assert!(
        comparison.mismatches.is_empty(),
        "{case} differs from stock Java 26.3"
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_TERRAIN_263"]
fn pilot() {
    compare("pilot", 12345, 1024, 1);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_TERRAIN_263"]
fn negative() {
    compare("negative", 0, -1, 1);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_TERRAIN_263"]
fn square() {
    compare("square", 12345, 1008, 32);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_TERRAIN_263"]
fn zero() {
    compare("zero", 0, -16, 32);
}

#[test]
fn java_26_3_biome_manager_rounding_and_section_vectors() {
    use crabgen_worldgen::biome::BiomeZoom;
    use sha2::{Digest, Sha256};
    // The stock lambda hashes the selected signed quart coordinates as
    // big-endian i32 triples. The unclamped choice includes the section halo.
    let vectors = [
        (
            0,
            [172_568_i32, 52, 292],
            [43_141, 13, 73],
            "753b315d73383ae5dff61d089bcaec6d775fde038b3f7525afd98c7606e13dc3",
        ),
        (
            0,
            [162_633, 53, 25],
            [40_657, 13, 6],
            "e25d398c3130e2125dfd5d8012bb0cc01960a49f5d1d07eeb4601e247a27b06b",
        ),
        (
            -12_345,
            [-172_568, -63, -292],
            [-43_143, -16, -74],
            "01be3f1d50053a74b127da11db0d3149378a64b54062d178b4b674c24b81c61e",
        ),
        (
            i64::MIN,
            [12_345, 319, -32_100],
            [3086, 79, -8025],
            "13c2256f27fda6635c93c9a6df05ffb3c252ad8f903169e13af914f05bb0b0f6",
        ),
    ];
    for (seed, block, target, expected) in vectors {
        let zoom = BiomeZoom::java_26_3(seed);
        assert_eq!(zoom.source(block), target);
        let section = block.map(|v| v >> 4);
        let [x, y, z] = section.map(|v| v * 4 - 1);
        let offset =
            |[qx, qy, qz]: [i32; 3]| u8::try_from((qx - x) + 6 * (qz - z) + 36 * (qy - y)).unwrap();
        let volume = zoom.section(section, offset);
        let [x, y, z] = section.map(|v| v * 16);
        let mut digest = Sha256::new();
        for (i, sample) in (0_i32..).zip(volume) {
            let pos = [x + (i & 15), y + (i >> 8), z + ((i >> 4) & 15)];
            let source = zoom.source(pos);
            assert_eq!(sample, offset(source), "{pos:?}");
            for coordinate in source {
                digest.update(coordinate.to_be_bytes());
            }
        }
        let golden: [u8; 32] =
            std::array::from_fn(|i| u8::from_str_radix(&expected[2 * i..2 * i + 2], 16).unwrap());
        assert_eq!(digest.finalize().as_slice(), golden);
    }
}
