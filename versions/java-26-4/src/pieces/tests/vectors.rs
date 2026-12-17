//! Optional stock JVM replay, including deliberately overlapping starts.

use super::*;
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

fn compounds<'a>(root: &'a Compound, key: &str) -> impl Iterator<Item = &'a Compound> {
    root[key]
        .as_list()
        .unwrap()
        .iter()
        .map(|tag| tag.as_compound().unwrap())
}

fn generate(source: &Pieces, row: &Compound) -> Generated {
    let name = row["id"].as_str().unwrap();
    let tag = row["tag"].as_compound().unwrap();
    let chunk = ["ChunkX", "ChunkZ"].map(|k| tag[k].as_int().unwrap());
    let [x, z] = chunk.map(|v| v * 16 + 8);
    let generated = source
        .generate(&Start {
            set: String::new(),
            structure: name.to_owned(),
            position: [x, 0, z],
        })
        .unwrap();
    assert_eq!(generated.chunk(), chunk);
    assert_eq!(generated.structure(), name);
    assert_eq!(
        generated.children().len(),
        tag["Children"].as_list().unwrap().len(),
        "{name} {chunk:?}"
    );
    for (i, (child, expected)) in generated
        .children()
        .iter()
        .zip(compounds(tag, "Children"))
        .enumerate()
    {
        assert_eq!(
            child, expected,
            "{} {name} {chunk:?} piece {i}",
            source.seed
        );
    }
    assert_eq!(&generated.tag(), tag, "{} {name} {chunk:?}", source.seed);
    let bounds = generated.bounds();
    assert_eq!(
        Tag::IntArray([bounds.min, bounds.max].concat()),
        row["bounds"],
        "{name} {chunk:?}"
    );
    generated
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_PIECES from PieceVectors.java"]
fn stock_pieces() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_PIECES").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let halo: Vec<_> = (-8..=8)
        .rev()
        .flat_map(|x| (-8..=8).rev().map(move |z| covering([x, z])))
        .collect();
    let full = structures([0, 0], &halo).unwrap();
    assert_eq!(
        full["References"].as_compound().unwrap()["minecraft:test"],
        doc.root["halo"]
    );
    let mut counts = Vec::new();
    for group in compounds(&doc.root, "groups") {
        let seed = group["seed"].as_long().unwrap();
        let forced = group["forced"].as_byte().unwrap() != 0;
        let source = Pieces::overworld(&data, &registry, seed).unwrap();
        let mut starts: Vec<_> = compounds(group, "starts")
            .map(|row| generate(&source, row))
            .collect();
        // Input order is arbitrary across workers. Reverse the stock order
        // to exercise reference collection independently of scheduling.
        starts.reverse();
        let pieces: usize = starts.iter().map(|s| s.children().len()).sum();
        let mut references = 0;
        let mut chunks = 0;
        for row in compounds(group, "chunks") {
            let chunk = ["x", "z"].map(|k| row[k].as_int().unwrap());
            let expected = row["structures"].as_compound().unwrap();
            let actual = structures(chunk, &starts).unwrap();
            assert_eq!(
                actual["References"], expected["References"],
                "{seed} {chunk:?} forced={forced}"
            );
            assert_eq!(&actual, expected, "{seed} {chunk:?} forced={forced}");
            for value in actual["References"].as_compound().unwrap().values() {
                let Tag::LongArray(items) = value else {
                    panic!("invalid reference type")
                };
                references += items.len();
            }
            chunks += 1;
        }
        counts.push((seed, forced, starts.len(), pieces, chunks, references));
    }
    assert_eq!(
        counts,
        [
            (12345, false, 17, 69, 425, 83),
            (12345, true, 252, 634, 100, 686),
            (0, false, 3, 3, 75, 8),
            (0, true, 272, 682, 100, 733),
        ]
    );
}
