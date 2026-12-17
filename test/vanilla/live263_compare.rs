//! Shared stock 26.3 checks for captured links and freshly generated starts.

use super::stock;
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use crabgen_worldgen::{
    beardifier::{Adjustment, Beardifier, Inputs, Rigid},
    biomes::{BiomeId, BiomeSampler},
    heightmaps::{Heightmaps, Kind, Rules, VOLUME},
    terrain::{Chunk, Terrain},
};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{BufReader, Read},
    path::PathBuf,
};

pub(super) fn input(name: &str) -> PathBuf {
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
pub(super) struct Comparison {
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

    pub(super) fn blocks(&mut self, chunk: &Chunk, expected: &stock::Expected) {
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

    pub(super) fn ordered(
        &mut self,
        pos: [i32; 2],
        actual: &stock::Marks,
        expected: &stock::Expected,
    ) {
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

    pub(super) fn biomes(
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

    pub(super) fn heights(&mut self, chunk: &Chunk, maps: &Heightmaps, expected: &stock::Expected) {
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

    pub(super) fn finish(self, case: &str, seed: i64, count: usize) {
        eprintln!("{case}, seed {seed}, {count} chunks: {self:?}");
        assert!(
            self.mismatches.is_empty(),
            "{case} differs from stock Java 26.3"
        );
    }
}

pub(super) type Owners<'a> = BTreeMap<[i32; 2], &'a Compound>;

pub(super) fn position(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|key| row[key].as_int().unwrap())
}

pub(super) fn array<const N: usize>(row: &Compound, name: &str) -> [i32; N] {
    let Tag::IntArray(values) = &row[name] else {
        panic!("Expected {name} int array");
    };
    values.as_slice().try_into().unwrap()
}

pub(super) fn rows<'a>(row: &'a Compound, name: &str) -> impl Iterator<Item = &'a Compound> {
    row[name]
        .as_list()
        .unwrap()
        .iter()
        .map(|tag| tag.as_compound().unwrap())
}

pub(super) fn adaptation(name: &str) -> Adjustment {
    match name {
        "bury" => Adjustment::Bury,
        "beard_thin" => Adjustment::BeardThin,
        "beard_box" => Adjustment::BeardBox,
        "encapsulate" => Adjustment::Encapsulate,
        _ => panic!("Unsupported terrain adaptation {name}"),
    }
}

fn check_selection(actual: &Inputs, target: &Compound) {
    let expected: Vec<_> = rows(target, "rigid")
        .map(|piece| {
            let [x, y, z, x1, y1, z1] = array(piece, "box");
            Rigid::new(
                [x, y, z],
                [x1, y1, z1],
                adaptation(piece["adjustment"].as_str().unwrap()),
                piece["delta"].as_int().unwrap(),
            )
            .unwrap()
        })
        .collect();
    let joints: Vec<[i32; 3]> = rows(target, "junctions")
        .map(|row| array(row, "source"))
        .collect();
    assert_eq!(actual.pieces(), expected, "{:?}", position(target));
    assert_eq!(actual.junctions(), joints, "{:?}", position(target));
}

fn bytes<const N: usize>(stream: &mut impl Read) -> [u8; N] {
    let mut data = [0; N];
    stream.read_exact(&mut data).unwrap();
    data
}

fn samples(
    stream: &mut impl Read,
    comparison: &mut Comparison,
    beard: &Beardifier,
    seed: i64,
    target: &Compound,
) {
    let pos = position(target);
    if !beard.is_empty() {
        assert_eq!(i64::from_be_bytes(bytes(stream)), seed);
        assert_eq!(
            pos,
            std::array::from_fn(|_| i32::from_be_bytes(bytes(stream)))
        );
    }
    let mut nonzero = 0;
    for index in 0..VOLUME {
        let at = coordinates(pos, index, 16);
        let expected = if beard.is_empty() {
            0
        } else {
            u32::from_be_bytes(bytes(stream))
        };
        nonzero += i32::from(f32::from_bits(expected) != 0.0);
        let value = beard.sample(at).to_bits();
        if value != expected {
            comparison.record("beardifier", || {
                format!("block {at:?}, stock {expected:#010x}, Rust {value:#010x}")
            });
        }
    }
    assert_eq!(target["nonzero"].as_int(), Some(nonzero));
}

pub(super) fn structures(
    pack: &DataPack,
    source: &Terrain,
    case: &str,
    targets: &[[i32; 2]],
    select: impl FnMut(&Owners<'_>, [i32; 2]) -> Inputs,
) {
    structures_at(
        &input("CRABGEN_STRUCTURES_263"),
        pack,
        source,
        case,
        targets,
        select,
    );
}

pub(super) fn structures_at(
    directory: &std::path::Path,
    pack: &DataPack,
    source: &Terrain,
    case: &str,
    targets: &[[i32; 2]],
    mut select: impl FnMut(&Owners<'_>, [i32; 2]) -> Inputs,
) {
    let seed = source.seed();
    let path = directory.join(format!("{case}.structures.nbt"));
    let limits = Limits::default();
    assert!(path.metadata().unwrap().len() <= u64::try_from(limits.max_bytes).unwrap());
    let root = decode(&fs::read(path).unwrap(), limits).unwrap().root;
    assert_eq!(root["DataVersion"].as_int(), Some(pack.data_version()));
    assert_eq!(root["seed"].as_long(), Some(seed));
    let owners: Owners<'_> = rows(&root, "owners")
        .map(|row| (position(row), row))
        .collect();
    assert_eq!(owners.len(), rows(&root, "owners").count());
    assert_eq!(targets.len(), rows(&root, "targets").count());
    let raw = File::open(directory.join(format!("{case}.beard.bin"))).unwrap();
    let mut values = BufReader::new(raw);
    stock::check_blocks(directory, source.blocks());
    let table = stock::biome_table(directory, pack, source.biomes());
    let rules = Rules::load(pack, source.blocks()).unwrap();
    let mut worker = source.worker();
    let mut sampler = source.biomes().sampler();
    let mut streams = stock::Streams::open(directory, case, i32::try_from(targets.len()).unwrap());
    let mut comparison = Comparison::default();
    for (&pos, target) in targets.iter().zip(rows(&root, "targets")) {
        assert_eq!(position(target), pos);
        let inputs = select(&owners, pos);
        check_selection(&inputs, target);
        let beard = inputs.finish();
        samples(&mut values, &mut comparison, &beard, seed, target);
        let expected = streams.next(seed, pos);
        let (chunk, marks) = worker.with_updates(pos, Some(&beard)).unwrap();
        assert_eq!(chunk.position, pos);
        comparison.ordered(pos, &marks, &expected);
        comparison.blocks(&chunk, &expected);
        comparison.biomes(&chunk, &expected, &table, &mut sampler);
        let maps = rules.compute(&chunk.blocks).unwrap();
        comparison.heights(&chunk, &maps, &expected);
    }
    streams.finish();
    assert_eq!(values.read(&mut [0]).unwrap(), 0, "Trailing density bytes");
    comparison.finish(case, seed, targets.len());
}
