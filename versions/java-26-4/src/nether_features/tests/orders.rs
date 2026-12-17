//! Controlled center order tests. External writes stay in the same chunks
//! between centers. Each case starts with new terrain and no structures.

use super::{Input, env, fs};
use crate::nether::{Terrain, Worker};
use crate::nether_features::{DecorationChunk, Features, StateId};
use crabgen_data::DataPack;
use std::collections::BTreeSet;

fn decorate(
    input: &mut Input<'_>,
    features: &Features<'_>,
    chunks: &mut [Option<DecorationChunk>],
    [x, z]: [i32; 2],
    size: usize,
) {
    let mut centers = BTreeSet::new();
    for _ in 0..size * size {
        let center = [input.int(), input.int()];
        assert!(centers.insert(center));
        let dx = usize::try_from(center[0] - x).unwrap();
        let dz = usize::try_from(center[1] - z).unwrap();
        assert!(dx < size && dz < size);
        let offsets: [usize; 9] = std::array::from_fn(|i| (dz + i / 3) * (size + 2) + dx + i % 3);
        let mut window = offsets.map(|i| chunks[i].take().unwrap());
        let traces = features.decorate_rows(&mut window, 3).unwrap();
        assert_eq!(traces.len(), 1);
        assert_eq!(input.slots(center, &traces[0]), 0);
        for (offset, chunk) in offsets.into_iter().zip(window) {
            chunks[offset] = Some(chunk);
        }
    }
}

fn replay(input: &mut Input<'_>, features: &Features<'_>, worker: &mut Worker<'_>) -> Vec<StateId> {
    let [x, z] = [input.int(), input.int()];
    let size = input.size();
    assert!(matches!(size, 10 | 12 | 14));
    let width = size + 2;
    let mut chunks = Vec::new();
    for i in 0..width * width {
        let at = [
            x - 1 + i32::try_from(i % width).unwrap(),
            z - 1 + i32::try_from(i / width).unwrap(),
        ];
        let terrain = worker.generate_terrain(at).unwrap();
        chunks.push(Some(features.prepare(terrain).unwrap()));
    }
    decorate(input, features, &mut chunks, [x, z], size);
    let targets = (width / 2 - 4)..(width / 2 + 4);
    let mut states = Vec::new();
    for (i, chunk) in chunks.into_iter().enumerate() {
        let chunk = chunk.unwrap();
        assert_eq!(input.chunk(&chunk), 0);
        if targets.contains(&(i % width)) && targets.contains(&(i / width)) {
            states.extend_from_slice(&chunk.terrain().blocks);
        }
    }
    states
}

fn differences(first: &[StateId], second: &[StateId]) -> usize {
    assert_eq!(first.len(), second.len());
    first.iter().zip(second).filter(|(a, b)| a != b).count()
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER_ORDERS from NetherFeatureVectors --orders"]
fn stock_overlapping_centers() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_NETHER_ORDERS").unwrap()).unwrap();
    let mut input = Input(&bytes);
    assert_eq!(input.take::<4>(), *b"NRO1");
    let cases = input.size();
    assert!(matches!(cases, 6 | 8));
    let terrain = Terrain::new(&data, 12345).unwrap();
    let features = Features::new(&data, &terrain).unwrap();
    let mut worker = terrain.worker();
    let mut next = || replay(&mut input, &features, &mut worker);
    let bastion = next();
    assert_eq!(differences(&bastion, &next()), 435);
    let origin = next();
    assert_eq!(differences(&origin, &next()), 7290);
    let one_ring = next();
    assert_eq!(differences(&origin, &one_ring), 575);
    let columns = next();
    assert_eq!(differences(&origin, &columns), 595);
    assert_eq!(differences(&one_ring, &columns), 20);
    if cases == 8 {
        // The captured order varies by run. Check all slots and chunk payloads
        // against that exact sequence and keep the raw difference counts.
        let first = differences(&bastion, &next());
        let second = differences(&origin, &next());
        eprintln!("JFR order changed {first} bastion and {second} origin cells");
    }
    assert_eq!(input.0, &[] as &[u8]);
}
