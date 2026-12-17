//! Opt-in comparisons with stopped vanilla Overworld chunks.

use super::{Input, State, Tag, round_trip};
use crate::{
    ChunkPlan,
    palette::{CELLS, Kind, Palette},
    profile::WorldSettings,
    save::{self, SaveError, Store, terrain},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{
    biomes::{BiomeId, Biomes},
    heightmaps::{Kind as Height, Rules, VOLUME},
    terrain::{Chunk, Terrain},
};
use crabgen_nbt::Compound;

fn from_record(root: &Compound, registry: &BlockRegistry, source: &Biomes) -> Chunk {
    let mut chunk = Chunk {
        position: ["xPos", "zPos"].map(|k| root[k].as_int().unwrap()),
        blocks: Vec::with_capacity(VOLUME),
        biomes: Vec::with_capacity(VOLUME),
        updates: vec![false; VOLUME],
    };
    for section in sections(root) {
        let blocks = Palette::decode(&section["block_states"], Kind::BlockStates).unwrap();
        let biomes = Palette::decode(&section["biomes"], Kind::Biomes).unwrap();
        let ids: Vec<StateId> = blocks
            .entries()
            .iter()
            .map(|state| registry.state_id(&state.id, &state.properties).unwrap())
            .collect();
        let names: Vec<BiomeId> = biomes
            .entries()
            .iter()
            .map(|state| source.id(&state.id).unwrap())
            .collect();
        chunk
            .blocks
            .extend(blocks.indices().iter().map(|&i| ids[usize::from(i)]));
        chunk
            .biomes
            .extend(biomes.indices().iter().map(|&i| names[usize::from(i)]));
    }
    let updates = root["PostProcessing"].as_list().unwrap();
    assert_eq!(updates.len(), 24);
    for (section, positions) in updates.iter().enumerate() {
        for offset in positions.as_list().unwrap() {
            let Tag::Short(offset) = offset else {
                panic!("expected local short")
            };
            let packed = usize::try_from(*offset).unwrap();
            assert!(packed < CELLS);
            let x = packed % 16;
            let y = packed / 16 % 16;
            let z = packed / 256;
            let index = section * CELLS + y * 256 + z * 16 + x;
            assert!(!std::mem::replace(&mut chunk.updates[index], true));
        }
    }
    chunk
}

fn sections(root: &Compound) -> Vec<&Compound> {
    let mut result = Vec::new();
    for section in root["sections"].as_list().unwrap() {
        let fields = section.as_compound().unwrap();
        if fields.contains_key("block_states") {
            result.push(fields);
        }
    }
    result.sort_unstable_by_key(|section| section["Y"].as_byte().unwrap());
    assert_eq!(result.len(), 24);
    result
}

fn encode_chunk(
    chunk: &Chunk,
    registry: &BlockRegistry,
    biomes: &Biomes,
    rules: &Rules,
) -> Compound {
    let maps = rules.compute(&chunk.blocks).unwrap();
    let heightmaps = terrain::Heightmaps {
        world_surface: maps.get(Height::WorldSurface).packed(),
        ocean_floor: maps.get(Height::OceanFloor).packed(),
        motion_blocking: maps.get(Height::MotionBlocking).packed(),
        motion_blocking_no_leaves: maps.get(Height::MotionBlockingNoLeaves).packed(),
    };
    let input = Input {
        position: chunk.position,
        blocks: &chunk.blocks,
        biomes: &chunk.biomes,
        updates: &chunk.updates,
        heightmaps: &heightmaps,
    };
    let fields = terrain::encode(
        input,
        |id| {
            let block = registry.state(id)?;
            let mut value = State::new(block.name());
            value.properties = block
                .palette_properties()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            Some(value)
        },
        |id| biomes.name(id),
    )
    .unwrap();
    round_trip(fields)
}

fn compare(reference: &Compound, actual: &Compound, position: [i32; 2]) {
    for name in [
        "xPos",
        "zPos",
        "yPos",
        "DataVersion",
        "Heightmaps",
        "PostProcessing",
    ] {
        assert_eq!(
            reference[name], actual[name],
            "chunk {position:?}, field {name}"
        );
    }
    assert!(!actual.contains_key("status"));
    for (saved, rebuilt) in sections(reference).iter().zip(sections(actual)) {
        assert_eq!(saved["Y"], rebuilt["Y"]);
        for (name, kind) in [
            ("block_states", Kind::BlockStates),
            ("biomes", Kind::Biomes),
        ] {
            let expected = Palette::decode(&saved[name], kind).unwrap();
            let decoded = Palette::decode(&rebuilt[name], kind).unwrap();
            if let Some(cell) = expected
                .states()
                .zip(decoded.states())
                .position(|(a, b)| a != b)
            {
                panic!(
                    "chunk {position:?} Y={:?} {name} cell {cell}: {:?} != {:?}",
                    saved["Y"],
                    expected.state(cell),
                    decoded.state(cell)
                );
            }
        }
    }
}

#[test]
#[ignore = "requires the local 26.4 cache with reports and two stopped frozen pilot saves"]
fn stopped_terrain_records() {
    let data = DataPack::open(crate::test_runs().join("data-dev/26.4")).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let rules = Rules::load(&data, &registry).unwrap();
    let biomes = Biomes::overworld(&data, 12_345).unwrap();
    let chunks = ChunkPlan::square(512, 16_384, 16_384).unwrap();
    for name in ["02-frozen", "03-frozen"] {
        let world = crate::test_runs().join("pilot").join(name).join("world");
        let coverage =
            save::visit_records(&world, WorldSettings::normal(12_345), &chunks, |record| {
                if record.store == Store::Terrain {
                    let root = &record.document.root;
                    let chunk = from_record(root, &registry, &biomes);
                    let actual = encode_chunk(&chunk, &registry, &biomes, &rules);
                    compare(root, &actual, chunk.position);
                }
                Ok::<(), SaveError>(())
            })
            .unwrap();
        assert_eq!(coverage.terrain, 1024);
    }
}

#[test]
#[ignore = "requires the local 26.4 cache with reports"]
fn generated_terrain_fields() {
    let data = DataPack::open(crate::test_runs().join("data-dev/26.4")).unwrap();
    let source = Terrain::overworld(&data, 0).unwrap();
    let rules = Rules::load(&data, source.blocks()).unwrap();
    let chunk = source.worker().generate_terrain([-1, 0]).unwrap();
    let fields = encode_chunk(&chunk, source.blocks(), source.biomes(), &rules);
    assert!(!fields.contains_key("status"));
    let read = from_record(&fields, source.blocks(), source.biomes());
    assert_eq!(read.position, chunk.position);
    assert_eq!(read.blocks, chunk.blocks);
    assert_eq!(read.biomes, chunk.biomes);
    assert_eq!(read.updates, chunk.updates);
}
