//! Reader for the two unticked pilot volumes emitted by `population_inputs.py`.
//! Test-only code shared by the 26.4 planner and the entity store adapter.

use super::java::{
    biomes::BiomeId,
    heightmaps::VOLUME,
    light,
    neighborhood::Features,
    population_rules::{Plan, Rules},
    terrain::{Chunk, Terrain},
};
use crabgen_data::{DataPack, blocks::StateId};
use std::{
    fs::File,
    io::{BufReader, Read},
};

fn data() -> DataPack {
    DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap()
}

struct Input(BufReader<File>);

impl Input {
    fn read<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes).unwrap();
        bytes
    }

    fn count(&mut self) -> usize {
        u32::from_le_bytes(self.read()) as usize
    }

    fn volume<T: Copy>(&mut self, mut resolve: impl FnMut(usize) -> T) -> Vec<T> {
        let mut values = Vec::with_capacity(VOLUME);
        for _ in 0..self.count() {
            let n = self.count();
            assert!(n > 0 && n <= VOLUME - values.len());
            values.resize(values.len() + n, resolve(self.count()));
        }
        assert_eq!(values.len(), VOLUME);
        values
    }

    fn layer(&mut self) -> Option<light::Layer> {
        (self.read() == [1]).then(|| Box::new(self.read()))
    }

    fn chunk(&mut self, biomes: &[BiomeId]) -> (Chunk, [light::Section; light::SECTIONS], Vec<u8>) {
        let position = std::array::from_fn(|_| i32::from_le_bytes(self.read()));
        let blocks = self.volume(|id| StateId::new(u16::try_from(id).unwrap()));
        let biomes = self.volume(|id| biomes[id]);
        let light = std::array::from_fn(|_| light::Section {
            sky: self.layer(),
            block: self.layer(),
        });
        let size = self.count();
        assert!(size < 1_000_000);
        let mut payload = vec![0; size];
        self.0.read_exact(&mut payload).unwrap();
        (
            Chunk {
                position,
                blocks,
                biomes,
                updates: vec![false; VOLUME],
            },
            light,
            payload,
        )
    }
}

pub(super) fn visit(mut handler: impl FnMut(i64, [i32; 2], &Plan, &[u8])) {
    let data = data();
    let mut input = Input(BufReader::new(
        File::open(std::env::var_os("CRABGEN_PILOTS").unwrap()).unwrap(),
    ));
    for expected_seed in [12345, 0] {
        let seed = i64::from_le_bytes(input.read());
        assert_eq!(seed, expected_seed);
        let terrain = Terrain::overworld(&data, seed).unwrap();
        let features = Features::new(&data, &terrain).unwrap();
        let rules = Rules::load(&data, &terrain).unwrap();
        let biomes = data
            .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
            .unwrap()["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| terrain.biomes().id(name.as_str().unwrap()).unwrap())
            .collect::<Vec<_>>();
        let count = input.count();
        assert_eq!(count, 1024);
        for _ in 0..count {
            let (chunk, light, expected) = input.chunk(&biomes);
            let at = chunk.position;
            let chunk = features.prepare(chunk).unwrap();
            let plan = rules.plan(&terrain, &chunk, &light).unwrap();
            assert_eq!(plan.summary.accepted, plan.inhabitants.len() as u64);
            handler(seed, at, &plan, &expected);
        }
    }
    assert_eq!(input.0.read(&mut [0]).unwrap(), 0);
}
