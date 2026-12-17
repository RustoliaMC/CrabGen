use super::*;
use crate::heightmaps::VOLUME;
use crate::light::rules::Block;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{fs, path::Path};

const AIR: StateId = StateId::new(0);
const ROCK: StateId = StateId::new(1);
const LAMP: StateId = StateId::new(2);
const WATER: StateId = StateId::new(3);
const SLAB: StateId = StateId::new(4);
const DIM: StateId = StateId::new(5);

fn fixture() -> Rules {
    let clear = Optics {
        air: false,
        dampening: 0,
        emission: 0,
        faces: [0; 6],
    };
    let states = [
        Optics { air: true, ..clear },
        Optics {
            dampening: 15,
            ..clear
        },
        Optics {
            emission: 15,
            ..clear
        },
        Optics {
            dampening: 1,
            ..clear
        },
        Optics {
            faces: [1, 0, 0, 0, 0, 0],
            ..clear
        },
        Optics {
            emission: 4,
            ..clear
        },
    ];
    let mut occluded = [0; 64];
    occluded[0] = 2;
    occluded[1] = 3;
    Rules {
        air: AIR,
        stone: ROCK,
        states: Box::new(states),
        occluded,
    }
}

fn cell(x: usize, y: usize, z: usize) -> usize {
    x + 16 * z + 256 * y
}

#[test]
fn crosses_both_chunk_boundaries_and_overrides_dim_sources() {
    let rules = fixture();
    let mut worker = rules.worker();
    let empty = vec![AIR; VOLUME];
    let mut diagonal = empty.clone();
    diagonal[cell(15, 0, 15)] = LAMP;
    let mut center = empty.clone();
    center[cell(0, 0, 0)] = DIM;
    let mut inputs = [empty.as_slice(); 9];
    inputs[0] = &diagonal;
    inputs[4] = &center;
    let result = worker.compute(inputs).unwrap();
    // Manhattan distances two and three. The even index is low.
    let values = result[1].block.as_ref().unwrap();
    assert_eq!(values[0], 0xcd);
    assert_eq!(values[6], 0x01);
    assert_eq!(result[0].block.as_ref().unwrap()[15 * 128], 0xbc);
    assert!(result[2].block.is_none());
    assert!(result[2].sky.is_some());
    assert!(result[3].sky.is_none());
    // A reused worker must discard every source and occupied section.
    let clear = worker.compute([empty.as_slice(); 9]).unwrap();
    assert!(clear.iter().all(|section| *section == Section::default()));
}

#[test]
fn initialized_neighbors_receive_light_but_do_not_emit_it() {
    let rules = fixture();
    let mut worker = rules.worker();
    let empty = vec![AIR; 65_536];
    let mut west = empty.clone();
    let mut center = empty.clone();
    west[cell(15, 0, 1)] = LAMP;
    center[cell(15, 0, 1)] = LAMP;
    let mut inputs = [empty.as_slice(); 9];
    inputs[3] = &west;
    inputs[4] = &center;
    let mut status = [Status::InitializeLight; 9];
    status[3] = Status::Full;
    let spill = worker.nether_at(inputs, status).unwrap();
    assert_eq!(spill[0].block.as_ref().unwrap()[15 * 128 + 8], 0xcd);
    let bottom = spill[1].block.as_ref().unwrap();
    assert_eq!(bottom[8], 0xde);
    assert_eq!(bottom[15], 0);
    status[4] = Status::Full;
    status[3] = Status::InitializeLight;
    let lit = worker.nether_at(inputs, status).unwrap();
    let bottom = lit[1].block.as_ref().unwrap();
    assert_eq!(bottom[8], 0x10);
    assert_eq!(bottom[15], 0xfe);
}

#[test]
fn direct_sky_spills_only_towards_shaded_neighbor_faces() {
    let rules = fixture();
    let mut worker = rules.worker();
    let empty = vec![AIR; VOLUME];
    let mut neighbor = empty.clone();
    neighbor[cell(0, 32, 8)] = WATER;
    let mut inputs = [empty.as_slice(); 9];
    inputs[4] = &neighbor;
    let mut status = [Status::InitializeLight; 9];
    status[3] = Status::Full;
    let spill = worker.overworld_at(inputs, status).unwrap();
    let first = spill[3].sky.as_ref().unwrap();
    // Only the water surface receives a direct step. Open air around
    // it receives a second, dimmer step via that column.
    assert_eq!(first[cell(0, 0, 8) / 2], 0xde);
    assert_eq!(first[cell(0, 1, 8) / 2], 0xcd);
    assert_eq!(first[cell(0, 0, 9) / 2], 0xcd);
    assert!(spill[4].sky.is_none());
    status[4] = Status::Terrain;
    let dark = worker.overworld_at(inputs, status).unwrap();
    assert!(dark.iter().all(|s| s == &Section::default()));
}

#[test]
fn vertical_light_and_shadow_across_both_section_edges() {
    let rules = fixture();
    let mut worker = rules.worker();
    let mut chunk = vec![AIR; VOLUME];
    chunk[cell(0, 383, 0)] = LAMP;
    chunk[cell(2, 383, 0)] = WATER;
    chunk[cell(4, 383, 0)] = ROCK;
    chunk[cell(6, 383, 0)] = SLAB;
    chunk[cell(8, 0, 0)] = LAMP;
    let lit = worker.compute([chunk.as_slice(); 9]).unwrap();
    assert_eq!(lit[25].block.as_ref().unwrap()[0], 0xde);
    assert!(
        lit[25]
            .sky
            .as_ref()
            .unwrap()
            .iter()
            .all(|&value| value == 255)
    );
    assert_eq!(lit[0].block.as_ref().unwrap()[15 * 128 + 4], 0xde);
    let sky = lit[24].sky.as_ref().unwrap();
    assert_eq!(sky[15 * 128 + 1], 0xfe);
    assert_eq!(sky[15 * 128 + 2], 0xf0);
    assert_eq!(sky[15 * 128 + 3], 0xff);
    assert_eq!(sky[14 * 128 + 3], 0xfe);
}

#[test]
fn invalid_input_is_recoverable() {
    let rules = fixture();
    let mut worker = rules.worker();
    assert!(matches!(
        worker.compute([&[]; 9]),
        Err(Error::Volume {
            index: 0,
            expected: VOLUME,
            actual: 0
        })
    ));
    let mut chunk = vec![ROCK; VOLUME];
    let invalid = StateId::new(72);
    chunk[VOLUME - 1] = invalid;
    assert!(
        matches!(worker.compute([chunk.as_slice();9]),Err(Error::UnknownState(id)) if id==invalid)
    );
    chunk[VOLUME - 1] = ROCK;
    let lit = worker.compute([chunk.as_slice(); 9]).unwrap();
    assert!(lit[..25].iter().all(|s| s == &Section::default()));
    assert!(lit[25].sky.is_some());
}

#[test]
#[ignore = "requires the verified cache and CRABGEN_LIGHT_VECTORS"]
fn stock_state_optics() {
    let pack =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&pack, &blocks).unwrap();
    let path = std::env::var("CRABGEN_LIGHT_VECTORS").unwrap();
    let bytes = fs::read(path).unwrap();
    let mut input = bytes.as_slice();
    for number in 0..blocks.state_count() {
        let id = StateId::new(u16::try_from(number).unwrap());
        let state = blocks.state(id).unwrap();
        let block = Block {
            state,
            name: state.name().trim_start_matches("minecraft:"),
        };
        let actual = rules.states[number];
        let (attrs, rest) = input.split_at(3);
        input = rest;
        assert_eq!(
            attrs,
            [actual.dampening, actual.emission, u8::from(actual.air)],
            "optics {number} {} {:?}",
            block.name,
            state.properties().collect::<Vec<_>>()
        );
        for (dir, mask) in faces::geometry(block).iter().enumerate() {
            for (line, &bits) in mask.iter().enumerate() {
                let (bytes, rest) = input.split_at(2);
                input = rest;
                assert_eq!(
                    u16::from_be_bytes(bytes.try_into().unwrap()),
                    bits,
                    "face {dir} row {line} of {number} {} {:?}",
                    block.name,
                    state.properties().collect::<Vec<_>>()
                );
            }
        }
    }
    assert_eq!(input, b"");
}

#[test]
fn end_sky_sources_follow_completed_neighbor_writes() {
    let rules = fixture();
    let mut worker = rules.worker();
    let empty = vec![AIR; 65_536];
    let mut center = empty.clone();
    let mut west = empty.clone();
    for y in 0..=63 {
        center[cell(0, y, 8)] = ROCK;
    }
    for y in 0..=81 {
        west[cell(15, y, 8)] = ROCK;
    }
    let relight = |worker: &mut Worker<'_>, cells: &[StateId]| {
        let mut inputs = [empty.as_slice(); 9];
        inputs[3] = &west;
        inputs[4] = cells;
        worker.end(inputs).unwrap()
    };
    let prior = relight(&mut worker, &center);
    for y in 64..=81 {
        center[cell(0, y, 8)] = ROCK;
    }
    let final_layers = relight(&mut worker, &center);
    for y in 64..=82 {
        let section = 1 + y / 16;
        let byte = cell(0, y % 16, 8) / 2;
        // Adjacent X=1 stays exposed. The even nibble goes dark up to the new top.
        assert_eq!(prior[section].sky.as_ref().unwrap()[byte], 0xff);
        assert_eq!(
            final_layers[section].sky.as_ref().unwrap()[byte],
            if y < 82 { 0xf0 } else { 0xff }
        );
    }
}

#[test]
fn switching_dimensions_restores_boundaries_and_clears_sky() {
    let rules = fixture();
    let mut worker = rules.worker();
    let mut chunk = vec![AIR; 65_536];
    chunk[0] = LAMP;
    chunk[65_535] = LAMP;
    let end = worker.end([&chunk; 9]).unwrap();
    assert!(end[0].block.is_some());
    assert!(end[17].block.is_some());
    assert!(end[17].sky.is_some());
    let nether = worker.nether([&chunk; 9]).unwrap();
    for (a, b) in end.iter().zip(nether) {
        assert_eq!(a.block, b.block);
        assert!(b.sky.is_none());
    }
    let tall = vec![ROCK; VOLUME];
    assert!(worker.nether([&tall; 9]).is_err());
    assert!(worker.compute([&chunk; 9]).is_err());
    let land = worker.compute([&tall; 9]).unwrap();
    assert_eq!(land, rules.worker().compute([&tall; 9]).unwrap());
    assert_eq!(worker.end([&chunk; 9]).unwrap(), end);
}
