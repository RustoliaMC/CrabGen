use super::*;
use crabgen_nbt::{Document, Limits, decode, encode as encode_nbt};

mod pilot;
mod updates;

fn empty_maps() -> Heightmaps {
    Heightmaps {
        world_surface: [0; 37],
        ocean_floor: [0; 37],
        motion_blocking: [0; 37],
        motion_blocking_no_leaves: [0; 37],
    }
}

fn round_trip(root: Compound) -> Compound {
    let document = Document {
        name: String::new(),
        root,
    };
    let bytes = encode_nbt(&document, Limits::default()).unwrap();
    let copy = decode(&bytes, Limits::default()).unwrap();
    assert_eq!(copy, document);
    copy.root
}

#[test]
fn emits_only_partial_fields_with_cached_first_use_palettes() {
    let mut blocks = vec![1_u16; VOLUME];
    blocks[1] = 0;
    blocks[CELLS + 2] = 0;
    let mut biomes = vec![0_u8; VOLUME];
    biomes[CELLS - 1] = 1;
    let mut block_calls = 0;
    let mut biome_calls = 0;
    let mut log = State::new("minecraft:oak_log");
    log.properties.insert("axis".into(), "x".into());
    let fields = encode(
        Input {
            position: [-33, 32],
            blocks: &blocks,
            biomes: &biomes,
            updates: &vec![false; VOLUME],
            heightmaps: &empty_maps(),
        },
        |id| {
            block_calls += 1;
            Some(if id == 0 {
                log.clone()
            } else {
                State::new("minecraft:stone")
            })
        },
        |id| {
            biome_calls += 1;
            Some(if id == 0 {
                "minecraft:forest"
            } else {
                "minecraft:plains"
            })
        },
    )
    .unwrap();
    assert_eq!((block_calls, biome_calls), (2, 2));
    let fields = round_trip(fields);
    assert_eq!(fields.len(), 7);
    assert!(!fields.contains_key("status"));
    assert!(!fields.contains_key("isLightOn"));
    assert_eq!(fields["xPos"], Tag::Int(-33));
    assert_eq!(fields["zPos"], Tag::Int(32));
    assert_eq!(fields["yPos"], Tag::Int(-4));
    assert_eq!(fields["DataVersion"], Tag::Int(5136));
    let sections = fields["sections"].as_list().unwrap();
    assert_eq!(sections.len(), 24);
    for (y, tag) in (-4..20).zip(sections) {
        let section = tag.as_compound().unwrap();
        assert_eq!(section["Y"], Tag::Byte(y));
        let palette = Palette::decode(&section["block_states"], Kind::BlockStates).unwrap();
        let expected = if y < -2 { 2 } else { 1 };
        assert_eq!(palette.entries().len(), expected);
        assert_eq!(palette.entries()[0].id, "minecraft:stone");
        if y == -4 {
            assert_eq!(palette.state(1), Some(&log));
            let biome = Palette::decode(&section["biomes"], Kind::Biomes).unwrap();
            assert_eq!(biome.state(CELLS - 1).unwrap().id, "minecraft:plains");
        }
    }
}

#[test]
fn updates_use_local_xyz_nibbles_in_column_order() {
    let mut flags = vec![false; VOLUME];
    // X, Y, Z at three different section heights and both world endpoints.
    for (x, y, z) in [
        (0, 0, 0),
        (1, 2, 3),
        (1, 15, 3),
        (0, 1, 4),
        (15, 16, 0),
        (15, 383, 15),
    ] {
        flags[x + 16 * z + 256 * y] = true;
    }
    let ids = vec![0_u8; VOLUME];
    let fields = encode(
        Input {
            position: [0, 0],
            blocks: &ids,
            biomes: &ids,
            updates: &flags,
            heightmaps: &empty_maps(),
        },
        |_| Some(State::new("minecraft:water")),
        |_| Some("minecraft:ocean"),
    )
    .unwrap();
    let fields = round_trip(fields);
    let Tag::List(TagType::List, groups) = &fields["PostProcessing"] else {
        panic!()
    };
    let shorts = |data: &[i16]| {
        Tag::List(
            TagType::Short,
            data.iter().copied().map(Tag::Short).collect(),
        )
    };
    assert_eq!(groups.len(), 24);
    assert_eq!(groups[0], shorts(&[0, 0x410, 0x3f1, 0x321]));
    assert_eq!(groups[1], shorts(&[0x00f]));
    assert_eq!(groups[2], Tag::List(TagType::End, vec![]));
    assert_eq!(groups[23], shorts(&[0xfff]));
}

#[test]
fn validates_volume_shape_positions_and_heights_before_resolution() {
    let ids = vec![0_u8; VOLUME];
    let updates = vec![false; VOLUME];
    let maps = empty_maps();
    let valid = Input {
        position: [-1, 0],
        blocks: &ids,
        biomes: &ids,
        updates: &updates,
        heightmaps: &maps,
    };
    let check = |input| encode(input, |_| None, |_| None).unwrap_err();
    for invalid in [
        Input {
            blocks: &ids[1..],
            ..valid
        },
        Input {
            biomes: &ids[..1],
            ..valid
        },
        Input {
            updates: &[],
            ..valid
        },
    ] {
        assert!(matches!(check(invalid), Error::Volume { .. }));
    }
    assert!(matches!(
        check(Input {
            position: [i32::MAX, 0],
            ..valid
        }),
        Error::Position(_)
    ));
    assert!(matches!(
        check(valid),
        Error::Unknown {
            kind: Kind::BlockStates,
            y: -4,
            cell: 0
        }
    ));
    for (word, value) in [(0, 385), (1, i64::MIN), (36, 1 << 36)] {
        let mut heights = empty_maps();
        heights.motion_blocking_no_leaves[word] = value;
        assert!(
            matches!(heightmaps(Dimension::Overworld, &heights), Err(Error::Heightmap { key:"MOTION_BLOCKING_NO_LEAVES", word: found }) if word == found)
        );
    }
}

#[test]
fn rejects_unresolved_biomes_and_malformed_block_entries() {
    let ids = vec![0_u8; VOLUME];
    let input = Input {
        position: [0, 0],
        blocks: &ids,
        biomes: &ids,
        updates: &vec![false; VOLUME],
        heightmaps: &empty_maps(),
    };
    let error = encode(input, |_| Some(State::new("minecraft:air")), |_| None).unwrap_err();
    assert!(matches!(
        error,
        Error::Unknown {
            kind: Kind::Biomes,
            y: -4,
            cell: 0
        }
    ));
    let error = encode(
        input,
        |_| Some(State::new("")),
        |_| Some("minecraft:plains"),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        Error::Palette {
            kind: Kind::BlockStates,
            y: -4,
            ..
        }
    ));
}
