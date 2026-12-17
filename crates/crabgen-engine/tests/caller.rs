//! Exercise the public stage API from a caller that owns the worker and inputs.
#![cfg(feature = "java-26-3")]

use crabgen_engine::{ChunkPos, DataPack, Error, QuartChunk, Stage, World, WorldId};

#[test]
#[ignore = "requires a 26.3 cache with registry reports"]
fn host_controls_biomes_and_worker_lifetime() {
    let data = DataPack::open_for(std::env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let id = WorldId(7);
    let world = World::normal_overworld(id, "26.3", 12345, &data).unwrap();
    assert_eq!(world.quart_stage(), Stage::Biomes);
    assert!(world.blocks().is_for(&data));
    for (slot, key) in world.biomes().names().enumerate() {
        let id = world.biomes().id(key).unwrap();
        assert_eq!(usize::from(id.index()), slot);
        assert_eq!(world.biomes().name(id), Some(key));
    }
    assert_eq!(world.binding().fingerprint, data.fingerprint());
    assert!(matches!(
        World::normal_overworld(id, "26.4", 0, &data),
        Err(Error::Release(_) | Error::Version { .. })
    ));
    assert!(World::normal_overworld(id, "unknown", 0, &data).is_err());

    let target = ChunkPos(1024, 1024);
    let mut worker = world.worker();
    let volumes: [QuartChunk; 9] = target
        .biome_window()
        .unwrap()
        .map(|pos| worker.biomes(pos).unwrap());
    let expected = worker.fresh_terrain(target).unwrap();
    assert_eq!(expected.updates.iter().map(Vec::len).sum::<usize>(), 11);
    let mut swapped = volumes.each_ref();
    swapped.swap(2, 6);
    assert!(matches!(
        worker.terrain(target, swapped),
        Err(Error::Neighbor { .. })
    ));
    let other = World::normal_overworld(id, "26.3", 12345, &data).unwrap();
    let mut foreign = volumes.each_ref();
    let wrong = other.worker().biomes(target).unwrap();
    foreign[4] = &wrong;
    assert!(matches!(
        worker.terrain(target, foreign),
        Err(Error::Binding(_))
    ));

    std::thread::scope(|scope| {
        let pending = scope.spawn(|| world.worker().terrain(target, volumes.each_ref()).unwrap());
        let distant = worker.fresh_terrain(ChunkPos(-1, -1)).unwrap();
        assert_eq!(distant.quarts.position(), ChunkPos(-1, -1));
        let actual = pending.join().unwrap();
        assert_eq!(actual.chunk.blocks, expected.chunk.blocks);
        assert_eq!(actual.chunk.biomes, expected.chunk.biomes);
        assert_eq!(actual.quarts.sections(), expected.quarts.sections());
        assert_eq!(actual.heights, expected.heights);
        assert_eq!(actual.chunk.updates, expected.chunk.updates);
        assert_eq!(actual.updates, expected.updates);
    });
}

#[cfg(feature = "java-26-4")]
#[test]
#[ignore = "requires both 26.3 and 26.4 caches with registry reports"]
fn same_seed_and_position_do_not_make_releases_interchangeable() {
    let older = DataPack::open_for(std::env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let newer = DataPack::open_for(std::env::var_os("CRABGEN_DATA").unwrap(), "26.4").unwrap();
    let id = WorldId(7);
    for (release, wrong) in [("26.3", &newer), ("26.4", &older)] {
        assert!(matches!(
            World::normal_overworld(id, release, 0, wrong),
            Err(Error::Version { .. })
        ));
    }
    let current = World::normal_overworld(id, "26.3", 0, &older).unwrap();
    let next = World::normal_overworld(id, "26.4", 0, &newer).unwrap();
    assert_ne!(current.binding().fingerprint, next.binding().fingerprint);
    assert_eq!(next.quart_stage(), Stage::NoiseBiomes);
    assert!(!current.blocks().is_for(&newer));
    let at = ChunkPos(-1, -1);
    let mut worker = current.worker();
    let inputs = at
        .biome_window()
        .unwrap()
        .map(|p| worker.biomes(p).unwrap());
    let foreign = next.worker().biomes(at).unwrap();
    let mut neighbors = inputs.each_ref();
    neighbors[4] = &foreign;
    assert!(matches!(worker.terrain(at, neighbors), Err(Error::Binding(pos)) if pos == at));
    assert!(matches!(
        next.worker().fresh_terrain(at),
        Err(Error::Unsupported {
            stage: Stage::Terrain,
            ..
        })
    ));
    let valid = worker.terrain(at, inputs.each_ref()).unwrap();
    let fresh = worker.fresh_terrain(at).unwrap();
    assert_eq!(valid.chunk.blocks, fresh.chunk.blocks);
    assert_eq!(valid.chunk.biomes, fresh.chunk.biomes);
    assert_eq!(valid.updates, fresh.updates);
}
