use super::*;
use crate::palette::CELLS;

fn checkpoint(settings: WorldSettings, noise: &[[u8; 64]]) -> Result<Document, Error> {
    let heights = terrain::Heightmaps {
        world_surface: [0; 37],
        ocean_floor: [0; 37],
        motion_blocking: [0; 37],
        motion_blocking_no_leaves: [0; 37],
    };
    let cells = vec![0_u8; 24 * CELLS];
    let updates = vec![false; cells.len()];
    let input = terrain::Input {
        position: [-2, 5],
        blocks: &cells,
        biomes: &cells,
        updates: &updates,
        heightmaps: &heights,
    };
    terrain(
        settings,
        input,
        noise,
        |_| Some(State::new("minecraft:air")),
        |id| match id {
            0 => Some("minecraft:plains"),
            1 => Some("minecraft:forest"),
            _ => None,
        },
    )
}

fn settings() -> WorldSettings {
    WorldSettings {
        structures: false,
        ..WorldSettings::normal(0)
    }
}

#[test]
fn keeps_terrain_status_pre_zoom_biomes_and_initial_maps() {
    let mut noise = [[0_u8; 64]; 24];
    noise[23][63] = 1;
    let document = checkpoint(settings(), &noise).unwrap();
    let limits = crabgen_nbt::Limits::default();
    let bytes = crabgen_nbt::encode(&document, limits).unwrap();
    let root = crabgen_nbt::decode(&bytes, limits).unwrap().root;
    assert_eq!(root["status"].as_str(), Some("minecraft:terrain"));
    assert!(!root.contains_key("isLightOn"));
    assert_eq!(root["LastUpdate"], Tag::Long(0));
    assert_eq!(root["InhabitedTime"], Tag::Long(0));
    for key in ["entities", "block_entities", "block_ticks", "fluid_ticks"] {
        assert_eq!(root[key].as_list().unwrap(), []);
    }
    for key in ["starts", "References"] {
        assert!(
            root["structures"].as_compound().unwrap()[key]
                .as_compound()
                .unwrap()
                .is_empty()
        );
    }
    let maps = root["Heightmaps"].as_compound().unwrap();
    assert_eq!(maps.len(), 6);
    assert_eq!(maps["WORLD_SURFACE_WG"], maps["WORLD_SURFACE"]);
    assert_eq!(maps["OCEAN_FLOOR_WG"], maps["OCEAN_FLOOR"]);
    let sections = root["sections"].as_list().unwrap();
    assert_eq!(sections.len(), 24);
    for (index, section) in sections.iter().enumerate() {
        let section = section.as_compound().unwrap();
        assert!(!section.contains_key("SkyLight"));
        assert!(!section.contains_key("BlockLight"));
        let quarts = section["noise_biomes"].as_compound().unwrap();
        if index == 23 {
            assert_eq!(quarts["data"], Tag::LongArray(vec![i64::MIN]));
        } else {
            assert!(!quarts.contains_key("data"));
        }
    }
}

#[test]
fn three_bit_indices_do_not_cross_word_boundaries() {
    let mut values = [0_u8; 64];
    values[..5].copy_from_slice(&[0, 1, 2, 3, 4]);
    values[20] = 4;
    values[21] = 3;
    values[63] = 2;
    let names = ["a", "b", "c", "d", "e"];
    let quarts = noise_palette(0, &values, &mut |id| names.get(usize::from(id)).copied()).unwrap();
    let Tag::LongArray(words) = &quarts.as_compound().unwrap()["data"] else {
        panic!("missing words")
    };
    assert_eq!(
        words,
        &[4 << 60 | 4 << 12 | 3 << 9 | 2 << 6 | 1 << 3, 3, 0, 2]
    );
}

#[test]
fn rejects_structure_settings_bad_counts_and_unresolved_quarts() {
    let mut noise = [[0_u8; 64]; 24];
    assert!(matches!(
        checkpoint(WorldSettings::normal(0), &noise),
        Err(Error::Settings(_))
    ));
    assert!(matches!(
        checkpoint(settings(), &noise[..23]),
        Err(Error::NoiseSections(23))
    ));
    noise[2][31] = 9;
    assert!(matches!(
        checkpoint(settings(), &noise),
        Err(Error::NoiseBiome { y: -2, cell: 31 })
    ));
}
