use super::*;
use crate::beardifier::{Adjustment, Rigid};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
fn bounds_allow_the_quart_halo() {
    assert!(validate([-1_874_999, 1_874_998]).is_ok());
    assert!(validate([-1_875_000, 0]).is_err());
    assert!(validate([0, i32::MAX]).is_err());
}

#[test]
fn palette_is_dense() {
    for (i, (id, _)) in PALETTE.into_iter().enumerate() {
        assert_eq!(usize::from(id.index()), i);
    }
}

fn array(tag: &Tag) -> &[i32] {
    let Tag::IntArray(data) = tag else {
        panic!("int array")
    };
    data
}

fn bytes(tag: &Tag) -> &[u8] {
    let Tag::ByteArray(data) = tag else {
        panic!("byte array")
    };
    data
}

fn adjustment([x, z]: [i32; 2]) -> Beardifier {
    let piece = Rigid::new(
        [x * 16 + 3, 68, z * 16 + 4],
        [x * 16 + 12, 73, z * 16 + 9],
        Adjustment::BeardBox,
        1,
    )
    .unwrap();
    Beardifier::new(vec![piece], vec![])
}

fn check(worker: &mut Worker<'_>, row: &Compound) {
    let at = ["x", "z"].map(|k| row[k].as_int().unwrap());
    let label = format!("{} {at:?}", worker.source.seed);
    let field = worker.cache.field(&worker.source.biomes.islands, at);
    assert_eq!(
        field.erosion.map(|e| e.to_bits().cast_signed()),
        array(&row["islands"]),
        "{label} erosion"
    );
    let quarts = bytes(&row["quarts"]);
    assert_eq!(quarts.len(), 1024);
    for y in 0..16 {
        let samples = worker.noise_section([at[0], y, at[1]]).unwrap();
        let base = usize::try_from(y).unwrap() * 64;
        for (i, id) in samples.into_iter().enumerate() {
            assert_eq!(id.index(), u16::from(quarts[base + i]), "{label} quart {i}");
        }
    }
    let input = (row["adjusted"] == Tag::Byte(1)).then(|| adjustment(at));
    let expected = array(&row["density"]);
    assert_eq!(expected.len(), 32768);
    worker
        .source
        .densities(at, &field, input.as_ref(), |index, value| {
            let bits = expected[index].cast_unsigned();
            assert_eq!(
                value.to_bits(),
                bits,
                "{label} density at {:?} actual {value} expected {}",
                [index % 16, index / 256, index / 16 % 16],
                f32::from_bits(bits)
            );
        });
    let chunk = if let Some(pieces) = input {
        worker.with_structures(at, &pieces)
    } else {
        worker.generate_terrain(at)
    }
    .unwrap();
    assert_eq!(chunk.position, at);
    assert_eq!(chunk.blocks.len(), VOLUME);
    assert_eq!(chunk.biomes.len(), VOLUME);
    assert_eq!(chunk.updates.len(), VOLUME);
    assert!(!chunk.updates.iter().any(|&v| v));
    let entries = bytes(&row["blocks"]);
    assert_eq!(entries.len(), VOLUME);
    for (i, &code) in entries.iter().enumerate() {
        let block = if code & 1 == 0 {
            worker.source.air
        } else {
            worker.source.stone
        };
        assert_eq!(chunk.blocks[i], block, "{label} state {i}");
        assert_eq!(
            chunk.biomes[i].index(),
            u16::from(code >> 1),
            "{label} biome {i}"
        );
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_END from EndVectors"]
fn stock_end() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let buffer = fs::read(env::var_os("CRABGEN_END").unwrap()).unwrap();
    let doc = decode(
        &buffer,
        Limits {
            max_bytes: 64 * 1024 * 1024,
            ..Limits::default()
        },
    )
    .unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 198);
    for batch in rows.chunks(33) {
        let seed = batch[0].as_compound().unwrap()["seed"].as_long().unwrap();
        let source = Terrain::new(&data, seed).unwrap();
        assert_eq!(source.min_y(), 0);
        for (id, name) in PALETTE {
            assert_eq!(Some(name), source.biomes().name(id));
            assert_eq!(Some(id), source.biomes().id(name));
        }
        let mut worker = source.worker();
        assert!(worker.noise_section([0, 16, 0]).is_err());
        for row in batch {
            let row = row.as_compound().unwrap();
            assert_eq!(row["seed"].as_long(), Some(seed));
            check(&mut worker, row);
        }
    }
}
