//! Stage admission can be tested without a registry or a running host.

use crabgen_engine::{ChunkPos, PROFILES, Stage, profile};

#[test]
fn exact_profiles_and_generation_dependencies() {
    assert!(profile("latest").is_none());
    assert!(profile("26.3.0").is_none());
    assert_eq!(profile("26.3").is_some(), cfg!(feature = "java-26-3"));
    assert_eq!(profile("26.4").is_some(), cfg!(feature = "java-26-4"));
    for &p in PROFILES {
        let earlier = p.release == "26.3";
        assert_eq!(p.data_version, if earlier { 5023 } else { 5136 });
        assert_eq!(p.step(Stage::NoiseBiomes).is_none(), earlier);
        assert_eq!(p.satisfies(Stage::Full, Stage::NoiseBiomes), !earlier);
        let mut previous = None;
        for &step in p.generation {
            assert_eq!(p.status(step.target.name()), Some(step.target));
            assert_eq!(step.required([0, 0]), previous);
            assert_eq!(step.required([i32::MIN, i32::MAX]), None);
            assert!(
                step.inputs()
                    .all(|(_, stage)| p.satisfies(step.target, stage))
            );
            previous = Some(step.target);
        }
        assert_eq!(previous, Some(Stage::Full));
        let terrain = p.step(Stage::Terrain).unwrap();
        assert_eq!(terrain.writes, Some(0));
        assert_eq!(terrain.inputs().count(), 289);
        assert_eq!(
            terrain.required([-1, 1]),
            Some(if earlier {
                Stage::Biomes
            } else {
                Stage::StructureStarts
            })
        );
        assert_eq!(terrain.required([-8, 8]), Some(Stage::StructureStarts));
        assert_eq!(terrain.required([9, 8]), None);
        assert_eq!(p.step(Stage::Features).unwrap().writes, Some(1));
    }
}

#[test]
fn chunk_envelope_checks_precede_offset_arithmetic() {
    let target = ChunkPos(-1, 31);
    let cells = target.biome_window().unwrap();
    assert_eq!(cells[0], ChunkPos(-2, 30));
    assert_eq!(cells[1], ChunkPos(-1, 30));
    assert_eq!(cells[4], target);
    assert_eq!(cells[8], ChunkPos(0, 32));
    for value in [i32::MIN, -1_874_992, 1_874_991, i32::MAX] {
        assert!(ChunkPos(value, 0).biome_window().is_err());
        assert!(ChunkPos(0, value).biome_window().is_err());
    }
    assert!(ChunkPos(-1_874_991, 1_874_990).biome_window().is_ok());
}

#[cfg(feature = "java-26-3")]
#[test]
#[ignore = "requires stock 26.3 LiveStatus output"]
fn stock_generation_table() {
    let file = std::path::PathBuf::from(std::env::var_os("CRABGEN_TERRAIN_263").unwrap())
        .join("graph.tsv");
    let text = std::fs::read_to_string(file).unwrap();
    let p = profile("26.3").unwrap();
    let mut rows = text.lines().filter(|line| line.starts_with("generate\t"));
    for step in p.generation {
        let fields: Vec<_> = rows.next().unwrap().split('\t').collect();
        assert_eq!(step.target.name(), fields[1]);
        assert_eq!(
            step.writes.map_or(-1, i32::from),
            fields[2].parse::<i32>().unwrap()
        );
        assert_eq!(
            step.direct
                .iter()
                .map(|s| s.name())
                .collect::<Vec<_>>()
                .join(","),
            fields[3]
        );
    }
    assert_eq!(rows.next(), None);
}
