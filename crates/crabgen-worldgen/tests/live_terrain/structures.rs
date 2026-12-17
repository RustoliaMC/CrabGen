//! Replay captured 26.3 owners and links, before Rust start generation.

use super::{Comparison, DataPack, Rules, Terrain, VOLUME, coordinates, input, stock};
use crabgen_nbt::{Compound, Limits, Tag, decode};
use crabgen_worldgen::beardifier::{Adjustment, Beardifier, Inputs, Rigid};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, Read},
    path::Path,
};

type Owners<'a> = BTreeMap<[i32; 2], &'a Compound>;

fn position(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|key| row[key].as_int().unwrap())
}

fn array<const N: usize>(row: &Compound, name: &str) -> [i32; N] {
    let Tag::IntArray(values) = &row[name] else {
        panic!("Expected {name} int array");
    };
    values.as_slice().try_into().unwrap()
}

fn rows<'a>(row: &'a Compound, name: &str) -> impl Iterator<Item = &'a Compound> {
    row[name]
        .as_list()
        .unwrap()
        .iter()
        .map(|tag| tag.as_compound().unwrap())
}

fn adaptation(name: &str) -> Adjustment {
    match name {
        "bury" => Adjustment::Bury,
        "beard_thin" => Adjustment::BeardThin,
        "beard_box" => Adjustment::BeardBox,
        "encapsulate" => Adjustment::Encapsulate,
        _ => panic!("Unsupported terrain adaptation {name}"),
    }
}

fn add_start(pack: &DataPack, inputs: &mut Inputs, name: &str, start: &Compound) {
    let config = pack.worldgen("structure", name).unwrap();
    let Some(rule) = config["terrain_adaptation"].as_str() else {
        return;
    };
    let adjustment = adaptation(rule);
    for child in rows(start, "Children") {
        let [x, y, z, x1, y1, z1] = array(child, "BB");
        let Some(mut piece) = inputs.piece([x, y, z], [x1, y1, z1]).unwrap() else {
            continue;
        };
        if config["type"] == "minecraft:stronghold" {
            piece.rigid(adjustment, 0);
            continue;
        }
        assert_eq!(config["type"], "minecraft:jigsaw");
        let element = child["pool_element"].as_compound().unwrap();
        match element["projection"].as_str().unwrap() {
            "rigid" => piece.rigid(adjustment, child["ground_level_delta"].as_int().unwrap()),
            "terrain_matching" => (),
            other => panic!("Unexpected projection {other}"),
        }
        for joint in rows(child, "junctions") {
            piece.junction(
                ["source_x", "source_ground_y", "source_z"].map(|key| joint[key].as_int().unwrap()),
            );
        }
    }
}

fn linked(pack: &DataPack, owners: &Owners<'_>, target: [i32; 2]) -> Inputs {
    let mut result = Inputs::new(target).unwrap();
    let row = owners[&target];
    let packed = row["structures"].as_compound().unwrap();
    let mut pending = BTreeMap::new();
    for (name, array) in packed["References"].as_compound().unwrap() {
        let Tag::LongArray(links) = array else {
            panic!("Expected {name} references")
        };
        pending.insert(name.as_str(), links.iter());
    }
    // The NBT compound sorts names. The manager records the cross-type order.
    for link in rows(row, "traversal") {
        let name = link["id"].as_str().unwrap();
        let at @ [x, z] = position(link);
        let expected = (i64::from(z) << 32) | i64::from(x.cast_unsigned());
        assert_eq!(pending.get_mut(name).unwrap().next(), Some(&expected));
        let owner = owners[&at]["structures"].as_compound().unwrap();
        let start = owner["starts"].as_compound().unwrap()[name]
            .as_compound()
            .unwrap();
        assert_eq!(start["id"].as_str(), Some(name));
        assert_eq!(start["ChunkX"].as_int(), Some(x));
        assert_eq!(start["ChunkZ"].as_int(), Some(z));
        add_start(pack, &mut result, name, start);
    }
    assert!(pending.values().all(|links| links.len() == 0));
    result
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

fn compare(directory: &Path, pack: &DataPack, case: &str, seed: i64, targets: &[[i32; 2]]) {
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
    let source = Terrain::overworld(pack, seed).unwrap();
    stock::check_blocks(directory, source.blocks());
    let table = stock::biome_table(directory, pack, source.biomes());
    let rules = Rules::load(pack, source.blocks()).unwrap();
    let mut worker = source.worker();
    let mut sampler = source.biomes().sampler();
    let mut streams = stock::Streams::open(directory, case, i32::try_from(targets.len()).unwrap());
    let mut comparison = Comparison::default();
    for (&pos, target) in targets.iter().zip(rows(&root, "targets")) {
        assert_eq!(position(target), pos);
        let inputs = linked(pack, &owners, pos);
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
    eprintln!(
        "{case}, seed {seed}, {} chunks: {comparison:?}",
        targets.len()
    );
    assert!(comparison.mismatches.is_empty(), "{case} differs from Java");
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_STRUCTURES_263 with pilot, negative and trial"]
fn captured_links_density_and_terrain() {
    let pack = DataPack::open_for(input("CRABGEN_DATA_263"), "26.3").unwrap();
    let directory = input("CRABGEN_STRUCTURES_263");
    compare(&directory, &pack, "pilot", 12345, &[[1024, 1024]]);
    compare(&directory, &pack, "negative", 0, &[[-1, -1]]);
    compare(
        &directory,
        &pack,
        "trial",
        12345,
        &[[1022, 1029], [1022, 1030]],
    );
}
