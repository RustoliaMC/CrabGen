use super::*;
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn crystal_and_frame_use_the_marker_for_ownership() {
    let at = [-42, 104, -1];
    let crystal = Entity::Crystal { at, yaw: 3.0 };
    assert_eq!(crystal.at(), at);
    assert_eq!(crystal.id(), "minecraft:end_crystal");
    let frame = Entity::Elytra {
        at,
        facing: Facing::North,
    };
    assert_eq!(frame.at(), at);
    assert_eq!(frame.id(), "minecraft:item_frame");
}

fn check_chunk(chunk: &DecorationChunk, row: &Compound) {
    let pos = chunk.terrain().position;
    let Tag::IntArray(runs) = &row["runs"] else {
        panic!("runs")
    };
    let mut i = 0;
    for &run in runs {
        let length = (run.cast_unsigned() >> 16) + 1;
        let state = StateId::new(u16::try_from(run & 0xffff).unwrap());
        for _ in 0..length {
            assert_eq!(
                chunk.terrain().blocks[i],
                state,
                "{pos:?} local ({},{},{})",
                i % 16,
                i / 256,
                i / 16 % 16
            );
            i += 1;
        }
    }
    assert_eq!(i, end::VOLUME);
    for kind in heightmaps::Kind::ALL {
        let expected = &row[kind.key()];
        assert_eq!(
            Tag::LongArray(chunk.live().get(kind).packed().to_vec()),
            *expected,
            "{pos:?} {kind:?}"
        );
    }
    assert_eq!(chunk.postprocessing(), &[] as &[Pos]);
    assert!(!chunk.terrain().updates.contains(&true));
    let expected = row["payloads"].as_list().unwrap();
    assert_eq!(
        chunk.block_entities().len(),
        expected.len(),
        "{pos:?} block entities"
    );
    for item in expected {
        let nbt = item.as_compound().unwrap();
        let at = ["x", "y", "z"].map(|key| nbt[key].as_int().unwrap());
        assert_eq!(chunk.block_entities().get(&at), Some(nbt), "{pos:?} {at:?}");
    }
    let residents = row["residents"].as_list().unwrap();
    assert_eq!(chunk.entities().len(), residents.len(), "{pos:?} residents");
    for (resident, saved) in chunk.entities().iter().zip(residents) {
        let saved = saved.as_compound().unwrap();
        assert_eq!(saved["id"].as_str(), Some(resident.id()));
        let coords = saved["Pos"].as_list().unwrap();
        for (value, expected) in coords.iter().zip(resident.at()) {
            let Tag::Double(value) = value else {
                panic!("Pos")
            };
            assert_eq!(value.floor().to_bits(), f64::from(expected).to_bits());
        }
        if let Entity::Crystal { yaw, .. } = resident {
            assert_eq!(saved["Rotation"].as_list().unwrap()[0], Tag::Float(*yaw));
        }
    }
}

fn check_slots(chunk: &DecorationChunk, slots: &[Slot], center: &Compound) {
    let expected = center["slots"].as_list().unwrap();
    let pos = chunk.terrain().position;
    assert_eq!(slots.len(), expected.len(), "{pos:?}");
    assert_eq!(slots.len(), chunk.trace.len());
    for ((slot, tag), (id, next)) in slots.iter().zip(expected).zip(&chunk.trace) {
        let info = tag.as_compound().unwrap();
        assert_eq!(info["id"].as_str(), Some(id.as_str()), "{pos:?}");
        assert_eq!(
            info["index"].as_int(),
            Some(i32::from(slot.index)),
            "{pos:?} {id}"
        );
        assert_eq!(
            info["step"].as_int(),
            Some(i32::from(slot.step)),
            "{pos:?} {id}"
        );
        assert_eq!(
            info["success"].as_byte(),
            Some(i8::from(slot.success)),
            "{pos:?} {id}"
        );
        assert_eq!(info["draws"].as_int(), Some(slot.draws), "{pos:?} {id}");
        assert_eq!(info["next"].as_long(), Some(*next), "{pos:?} {id}");
    }
    if let Some(tag) = center.get("structures") {
        assert_eq!(Some(chunk.structures()), tag.as_compound(), "{pos:?}");
    } else {
        assert_eq!(chunk.structures(), &pieces::structures(pos, &[]).unwrap());
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_END_FEATURES from EndFeatureVectors"]
fn stock_end_features() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_END_FEATURES").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let mut totals = [0; 4];
    for row in doc.root["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let seed = row["seed"].as_long().unwrap();
        let terrain = Terrain::new(&data, seed).unwrap();
        let mut worker = terrain.worker();
        let features =
            Features::new(&data, &terrain, row["structures"].as_byte() == Some(1)).unwrap();
        let Tag::IntArray(corner) = &row["corner"] else {
            panic!("corner")
        };
        let side = row["side"].as_int().unwrap();
        let width = usize::try_from(side + 2).unwrap();
        let mut chunks = Vec::new();
        for z in -1..=side {
            for x in -1..=side {
                let chunk = worker
                    .generate_terrain([corner[0] + x, corner[1] + z])
                    .unwrap();
                chunks.push(features.prepare(chunk).unwrap());
            }
        }
        assert!(features.decorate_rows(&mut chunks, 0).is_err());
        chunks.swap(0, 1);
        assert!(features.decorate_rows(&mut chunks, width).is_err());
        chunks.swap(0, 1);
        let mut traces = Vec::new();
        if seed == 0 {
            traces = features.decorate_rows(&mut chunks, width).unwrap();
        } else {
            for z in 0..width - 2 {
                traces.extend(
                    features
                        .decorate_row(&mut chunks[z * width..(z + 3) * width])
                        .unwrap(),
                );
            }
        }
        assert!(features.decorate_rows(&mut chunks, width).is_err());
        let centers = row["centers"].as_list().unwrap();
        assert_eq!(traces.len(), centers.len());
        for (i, (center, trace)) in centers.iter().zip(&traces).enumerate() {
            let index = (1 + i / (width - 2)) * width + 1 + i % (width - 2);
            check_slots(&chunks[index], trace, center.as_compound().unwrap());
            totals[0] += 1;
            totals[1] += trace.len();
        }
        let results = row["chunks"].as_list().unwrap();
        assert_eq!(results.len(), chunks.len());
        for (chunk, result) in chunks.iter().zip(results) {
            check_chunk(chunk, result.as_compound().unwrap());
            totals[2] += 1;
            totals[3] += chunk.entities().len();
        }
    }
    assert_eq!(totals, [202, 466, 410, 35]);
}
