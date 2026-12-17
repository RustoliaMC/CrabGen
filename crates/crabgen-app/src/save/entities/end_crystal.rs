//! End spike crystal payloads at generation time.

use super::{Compound, Entity, Tag};

impl Entity<'static> {
    /// Persist one fresh End spike crystal. Use the placement yaw and
    /// absolute crystal block position from the decoration callback.
    /// Fresh crystals show the base and have no beam target.
    #[must_use]
    pub fn end_crystal(at: [i32; 3], yaw: f32, uuid: [i32; 4]) -> Self {
        let [x, y, z] = at.map(f64::from);
        Self {
            id: "minecraft:end_crystal",
            uuid,
            position: [x + 0.5, y, z + 0.5],
            rotation: [yaw, 0.0],
            fields: Compound::from([("ShowBottom".into(), Tag::Byte(1))]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::entities::encode;
    use crabgen_data::DataPack;
    use crabgen_java_26_4::{
        end::Terrain,
        end_features::{Entity as Request, Features},
    };
    use crabgen_nbt::{Limits, decode};
    use std::{env, fs};

    #[test]
    fn west_spike_crosses_negative_z_boundary() {
        let entity = Entity::end_crystal([-42, 104, -1], 0.0, [2; 4]);
        assert!(encode([-3, -1], vec![entity]).unwrap().is_some());
    }

    #[test]
    #[ignore = "requires CRABGEN_DATA and CRABGEN_END_FEATURES from EndFeatureVectors"]
    fn stock_spike_crystals() {
        let bytes = fs::read(env::var_os("CRABGEN_END_FEATURES").unwrap()).unwrap();
        let doc = decode(&bytes, Limits::default()).unwrap();
        let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let mut count = 0;
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["side"].as_int() != Some(7) {
                continue;
            }
            let terrain = Terrain::new(&data, row["seed"].as_long().unwrap()).unwrap();
            let features = Features::new(&data, &terrain, false).unwrap();
            let mut worker = terrain.worker();
            let mut chunks = Vec::new();
            for z in -4..=4 {
                for x in -4..=4 {
                    let raw = worker.generate_terrain([x, z]).unwrap();
                    chunks.push(features.prepare(raw).unwrap());
                }
            }
            features.decorate_rows(&mut chunks, 9).unwrap();
            let results = row["chunks"].as_list().unwrap();
            assert_eq!(results.len(), chunks.len());
            for (chunk, item) in chunks.iter().zip(results) {
                let residents = item.as_compound().unwrap()["residents"].as_list().unwrap();
                assert_eq!(chunk.entities().len(), residents.len());
                for (request, tag) in chunk.entities().iter().zip(residents) {
                    let Request::Crystal { at, yaw } = *request else {
                        panic!("crystal")
                    };
                    let value = tag.as_compound().unwrap();
                    let Tag::IntArray(uuid) = &value["UUID"] else {
                        panic!("UUID")
                    };
                    let entity = Entity::end_crystal(at, yaw, uuid.as_slice().try_into().unwrap());
                    let saved = encode(chunk.terrain().position, vec![entity])
                        .unwrap()
                        .unwrap();
                    assert_eq!(&saved.root["Entities"].as_list().unwrap()[0], tag);
                    count += 1;
                }
            }
        }
        assert_eq!(count, 20);
    }
}
