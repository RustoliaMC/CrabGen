//! Replay stock 26.3 through the public API with caller-supplied neighbors.
#![cfg(test)]
#![cfg(feature = "java-26-3")]

#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;

use crabgen_engine::{ChunkPos, DataPack, Kind, World, WorldId};
use std::{env, path::PathBuf};

#[test]
#[ignore = "requires stock 26.3 pilot and negative captures and registry reports"]
fn supplied_biomes_match_stock_terrain() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let directory = PathBuf::from(env::var_os("CRABGEN_TERRAIN_263").unwrap());
    for (case, seed, x) in [("pilot", 12345, 1024), ("negative", 0, -1)] {
        let world = World::normal_overworld(WorldId(1), "26.3", seed, &pack).unwrap();
        stock::check_blocks(&directory, world.blocks());
        let table = stock::biome_table(&directory, &pack, world.biomes());
        let mut streams = stock::Streams::open(&directory, case, 1);
        let expected = streams.next(seed, [x, x]);
        streams.finish();
        let at = ChunkPos(x, x);
        let mut worker = world.worker();
        let neighbors = at
            .biome_window()
            .unwrap()
            .map(|p| worker.biomes(p).unwrap());
        let result = worker.terrain(at, neighbors.each_ref()).unwrap();
        assert_eq!(result.chunk.position, [x, x]);
        assert_eq!(result.quarts.position(), at);
        assert_eq!(result.updates, expected.marks, "{case}: section requests");
        assert!(
            result
                .chunk
                .blocks
                .iter()
                .map(|id| id.get())
                .eq(expected.blocks),
            "{case}: block states"
        );
        assert!(
            result
                .chunk
                .updates
                .iter()
                .copied()
                .map(u8::from)
                .eq(expected.flags),
            "{case}: update flags"
        );
        let lookup = |id: u16| table[usize::from(id)].unwrap();
        assert!(
            result
                .chunk
                .biomes
                .iter()
                .copied()
                .eq(expected.zoom.into_iter().map(lookup)),
            "{case}: biome zoom"
        );
        assert!(
            result
                .quarts
                .sections()
                .iter()
                .flatten()
                .copied()
                .eq(expected.quarts.into_iter().map(lookup)),
            "{case}: quart biomes"
        );
        let maps = [Kind::WorldSurface, Kind::OceanFloor]
            .into_iter()
            .chain(Kind::ALL);
        for (kind, values) in maps.zip(expected.heights) {
            let map = result.heights.get(kind);
            for (column, (&actual, expected)) in map.relative().iter().zip(values).enumerate() {
                assert_eq!(
                    i32::from(actual) - 64,
                    i32::from(expected.cast_signed()),
                    "{case}: {kind:?} at column {column}"
                );
            }
        }
    }
}
