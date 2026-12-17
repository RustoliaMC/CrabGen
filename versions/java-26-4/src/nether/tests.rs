use super::*;
use crate::beardifier::{Adjustment, Rigid};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

fn ints(tag: &Tag) -> &[i32] {
    let Tag::IntArray(values) = tag else {
        panic!("expected int array")
    };
    values
}

fn bytes(tag: &Tag) -> &[u8] {
    let Tag::ByteArray(values) = tag else {
        panic!("expected byte array")
    };
    values
}

fn controls(source: &Terrain, row: &Compound, at: [i32; 2]) {
    let [x0, z0] = at.map(|v| v * 16);
    let samples = ints(&row["samples"]);
    assert_eq!(samples.len(), 2560);
    for (index, column) in (0..).zip(samples.as_chunks::<10>().0) {
        let x = x0 + index % 16;
        let z = z0 + index / 16;
        let control = source.materials.samples(x, z);
        let climate = source.biomes().axes(x, z);
        for (i, &actual) in climate[..2].iter().chain(&control.noises).enumerate() {
            let bits = column[i + 1].cast_unsigned();
            assert_eq!(
                actual.to_bits(),
                bits,
                "{} ({x},{z}) noise {i} actual {actual} expected {}",
                source.seed(),
                f32::from_bits(bits)
            );
        }
        assert_eq!(
            control.depth,
            column[0],
            "{} ({x},{z}) depth",
            source.seed()
        );
    }
}

fn verify_field(worker: &Worker<'_>, row: &Compound, at: [i32; 2]) {
    let source = worker.source;
    let mask = source.carvers.mask(at).unwrap();
    let expected = ints(&row["density"]);
    let carved = bytes(&row["carved"]);
    assert_eq!(expected.len(), NOISE_HEIGHT * 256);
    assert_eq!(carved.len(), NOISE_HEIGHT * 256);
    assert_eq!(worker.density.len(), NOISE_HEIGHT * 256);
    for (i, &density) in worker.density.iter().enumerate() {
        let index = i32::try_from(i).unwrap();
        let xyz = [
            at[0] * 16 + index % 16,
            index / 256,
            at[1] * 16 + index / 16 % 16,
        ];
        let bits = expected[i].cast_unsigned();
        assert_eq!(
            density.to_bits(),
            bits,
            "{} {xyz:?} density actual {density} expected {}",
            source.seed(),
            f32::from_bits(bits)
        );
        assert_eq!(
            u8::from(mask.contains(xyz)),
            carved[i],
            "{} {xyz:?} cave mask",
            source.seed()
        );
    }
}

fn verify(worker: &mut Worker<'_>, row: &Compound) {
    let at = ["x", "z"].map(|key| row[key].as_int().unwrap());
    let seed = worker.source.seed();
    let label = format!("{seed} {at:?}");
    controls(worker.source, row, at);
    let expected = bytes(&row["quarts"]);
    assert_eq!(expected.len(), 1024);
    for (sy, section) in (0..).zip(expected.as_chunks::<64>().0) {
        let quarts = worker.noise_section([at[0], sy, at[1]]).unwrap();
        for (i, id) in quarts.into_iter().enumerate() {
            assert_eq!(
                id.index(),
                u16::from(section[i]),
                "{label} section {sy} quart {i}"
            );
        }
    }
    let chunk = if row["adjusted"] == Tag::Byte(1) {
        assert_eq!(at, [0, 0]);
        let piece = Rigid::new([2, 37, 4], [11, 43, 12], Adjustment::BeardBox, 2).unwrap();
        let input = Beardifier::new(vec![piece], Vec::new());
        worker.with_structures(at, &input).unwrap()
    } else {
        worker.generate_terrain(at).unwrap()
    };
    verify_field(worker, row, at);
    assert_eq!(chunk.position, at);
    assert_eq!(chunk.blocks.len(), VOLUME);
    assert_eq!(chunk.updates.len(), VOLUME);
    assert_eq!(chunk.biomes.len(), VOLUME);
    let codes = ints(&row["blocks"]);
    let biomes = bytes(&row["biomes"]);
    assert_eq!(codes.len(), VOLUME);
    assert_eq!(biomes.len(), VOLUME);
    for i in 0..VOLUME {
        let actual = i32::from(chunk.blocks[i].get()) * 2 + i32::from(chunk.updates[i]);
        let xyz = [i % 16, i / 256, i / 16 % 16];
        assert_eq!(
            chunk.biomes[i].index(),
            u16::from(biomes[i]),
            "{label} biome {xyz:?}"
        );
        assert_eq!(actual, codes[i], "{label} state and update {xyz:?}");
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER from NetherVectors"]
fn stock_nether() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_NETHER").unwrap()).unwrap();
    let document = decode(
        &bytes,
        Limits {
            max_bytes: 64 * 1024 * 1024,
            ..Limits::default()
        },
    )
    .unwrap();
    let rows = document.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 100);
    let seed = |item: &Tag| item.as_compound().unwrap()["seed"].as_long().unwrap();
    for group in rows.chunk_by(|a, b| seed(a) == seed(b)) {
        let source = Terrain::new(&data, seed(&group[0])).unwrap();
        assert_eq!(source.min_y(), 0);
        for (index, id) in (0..).zip([
            BiomeId::Wastes,
            BiomeId::Crimson,
            BiomeId::Warped,
            BiomeId::Valley,
            BiomeId::Deltas,
        ]) {
            assert_eq!(index, id.index());
            let name = source.biomes().name(id).unwrap();
            assert_eq!(Some(id), source.biomes().id(name));
        }
        let mut worker = source.worker();
        assert!(worker.noise_section([0, 16, 0]).is_err());
        assert!(worker.noise_section([0, -1, 0]).is_err());
        for row in group {
            verify(&mut worker, row.as_compound().unwrap());
        }
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA"]
fn worker_order_cannot_change_a_chunk() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let source = Terrain::new(&data, 0).unwrap();
    let mut worker = source.worker();
    let original = worker.generate_terrain([-1, 0]).unwrap();
    // The second neighborhood occupies exactly the same biome cache slots.
    worker.generate_terrain([33, -3]).unwrap();
    let reloaded = worker
        .with_structures([-1, 0], &Beardifier::default())
        .unwrap();
    assert_eq!(original.blocks, reloaded.blocks);
    assert_eq!(original.updates, reloaded.updates);
    assert_eq!(original.biomes, reloaded.biomes);
}

#[test]
fn bounds_are_checked_before_coordinate_scaling() {
    assert!(validate([-1_874_999, 1_874_998]).is_ok());
    assert!(validate([0, i32::MAX]).is_err());
    assert!(validate([i32::MIN, 0]).is_err());
}
