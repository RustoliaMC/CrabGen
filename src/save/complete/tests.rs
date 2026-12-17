use super::*;

#[test]
fn pending_entities_must_not_duplicate_the_packing_flag() {
    let mut entity = block_entity(Packing::Pending);
    entity.fields.insert("keepPacked".into(), Tag::Byte(1));
    assert!(matches!(
        block_entities(Dimension::Overworld, [-1, 0], vec![entity]),
        Err(Error::Entry { .. })
    ));
}

fn block_entity(packing: Packing) -> BlockEntity {
    BlockEntity {
        fields: Compound::from([
            ("id".into(), Tag::String("minecraft:chest".into())),
            ("x".into(), Tag::Int(-1)),
            ("y".into(), Tag::Int(5)),
            ("z".into(), Tag::Int(15)),
        ]),
        packing,
    }
}

const POSITION: [i32; 2] = [-1, 0];

fn structures() -> Compound {
    Compound::from([
        ("starts".into(), Tag::Compound(Compound::new())),
        ("References".into(), Tag::Compound(Compound::new())),
    ])
}

fn tick() -> Tick<'static> {
    Tick {
        id: "minecraft:gravel",
        at: [-16, 320, 1],
        delay: -2,
        priority: -3,
    }
}

fn sample(edit: impl FnOnce(&mut Input<'_, u8, u8>)) -> Result<Document, Error> {
    let cells = vec![0; heightmaps::VOLUME];
    let maps = terrain::Heightmaps {
        world_surface: [0; 37],
        ocean_floor: [0; 37],
        motion_blocking: [0; 37],
        motion_blocking_no_leaves: [0; 37],
    };
    let mut light = std::array::from_fn(|_| light::Section::default());
    light[0].block = Some(Box::new([0xab; 2048]));
    light[1].block = Some(Box::new([0x21; 2048]));
    light[24].sky = Some(Box::new([0xf0; 2048]));
    light[25].sky = Some(Box::new([0xff; 2048]));
    let marks = updates(
        POSITION,
        &[[-1, -64, 0], [-16, 319, 15], [-1, -64, 0], [-13, -62, 1]],
    )?;
    let ticks = [
        tick(),
        Tick {
            id: "minecraft:sand",
            priority: 3,
            delay: 0,
            ..tick()
        },
    ];
    let mut deferred = block_entity(Packing::Pending);
    deferred.fields.insert("y".into(), Tag::Int(6));
    deferred
        .fields
        .insert("id".into(), Tag::String("DUMMY".into()));
    let mut input = Input {
        terrain: terrain::Input {
            position: POSITION,
            blocks: &cells,
            biomes: &cells,
            heightmaps: &maps,
            updates: &marks,
        },
        structures: structures(),
        light: &light,
        last_update: 30,
        inhabited_time: 2,
        block_entities: vec![deferred, block_entity(Packing::Loaded)],
        block_ticks: &ticks,
        fluid_ticks: &[],
    };
    edit(&mut input);
    encode(
        input,
        |_| Some(State::new("minecraft:air")),
        |_| Some("minecraft:plains"),
    )
}

#[test]
fn preserves_boundaries_marks_ticks_and_both_entity_modes() {
    let limits = Limits::default();
    let bytes = crabgen_nbt::encode(&sample(|_| {}).unwrap(), limits).unwrap();
    let saved = crate::save::record::decode(
        &bytes,
        crabgen_anvil::ChunkPos { x: -1, z: 0 },
        crate::save::Store::Terrain,
        crate::profile::Dimension::Overworld,
    )
    .unwrap();
    let root = saved.root;
    assert_eq!(root["status"].as_str(), Some("minecraft:full"));
    assert_eq!(root["isLightOn"], Tag::Byte(1));
    assert_eq!(root["LastUpdate"], Tag::Long(30));
    assert_eq!(root["InhabitedTime"], Tag::Long(2));
    assert_eq!(root["structures"], Tag::Compound(structures()));
    assert_eq!(root["Heightmaps"].as_compound().unwrap().len(), 4);
    assert!(!root.contains_key("entities"));
    let sections = root["sections"].as_list().unwrap();
    assert_eq!(sections.len(), 26);
    for (y, row) in (-5..=20).zip(sections) {
        let fields = row.as_compound().unwrap();
        assert_eq!(fields["Y"], Tag::Byte(y));
        assert_eq!(fields.contains_key("block_states"), (-4..20).contains(&y));
        assert_eq!(fields.contains_key("biomes"), (-4..20).contains(&y));
        assert!(!fields.contains_key("noise_biomes"));
        assert_eq!(fields.contains_key("BlockLight"), y <= -4);
        assert_eq!(fields.contains_key("SkyLight"), y >= 19);
    }
    assert_eq!(
        sections[0].as_compound().unwrap()["BlockLight"],
        Tag::ByteArray(vec![0xab; 2048])
    );
    assert_eq!(
        sections[25].as_compound().unwrap()["SkyLight"],
        Tag::ByteArray(vec![0xff; 2048])
    );
    let marks = root["PostProcessing"].as_list().unwrap();
    assert_eq!(
        marks[0].as_list().unwrap(),
        [Tag::Short(15), Tag::Short(15), Tag::Short(0x123)]
    );
    assert_eq!(marks[23].as_list().unwrap(), [Tag::Short(0xff0)]);
    assert_eq!(root["fluid_ticks"], Tag::List(TagType::End, vec![]));
    let ticks = root["block_ticks"].as_list().unwrap();
    let first = ticks[0].as_compound().unwrap();
    assert_eq!(first["i"].as_str(), Some("minecraft:gravel"));
    assert_eq!(first["p"], Tag::Int(-3));
    assert_eq!(first["t"], Tag::Int(-2));
    assert_eq!(first["y"], Tag::Int(320));
    assert_eq!(
        ticks[1].as_compound().unwrap()["i"].as_str(),
        Some("minecraft:sand")
    );
    let entities = root["block_entities"].as_list().unwrap();
    assert_eq!(
        entities[0].as_compound().unwrap()["keepPacked"],
        Tag::Byte(1)
    );
    assert_eq!(
        entities[1].as_compound().unwrap()["keepPacked"],
        Tag::Byte(0)
    );
}

#[test]
fn missing_or_inconsistent_fields_fail_before_returning_a_full_record() {
    assert!(matches!(
        sample(|i| i.terrain.biomes = &[]),
        Err(Error::Terrain(_))
    ));
    assert!(matches!(
        sample(|i| i.inhabited_time = -1),
        Err(Error::Field("InhabitedTime"))
    ));
    assert!(matches!(
        sample(|i| i.structures.clear()),
        Err(Error::Field("structures"))
    ));
    assert!(matches!(
        sample(|i| i.block_entities[0].packing = Packing::Loaded),
        Err(Error::Entry { .. })
    ));
    let loaded = || block_entity(Packing::Loaded);
    assert!(block_entities(Dimension::Overworld, POSITION, vec![loaded(), loaded()]).is_err());
    let mut entity = loaded();
    entity.fields.insert("y".into(), Tag::Int(-65));
    assert!(block_entities(Dimension::Overworld, POSITION, vec![entity]).is_err());
    assert!(block_entities(Dimension::Overworld, [0, 0], vec![loaded()]).is_err());
    assert!(updates(POSITION, &[[-16, 320, 2]]).is_err());
    assert!(updates(POSITION, &[[0, 5, 2]]).is_err());
}

#[test]
fn scheduled_ticks_require_valid_keys_owner_priority_and_unique_types_per_cell() {
    for invalid in [
        Tick {
            id: "minecraft:",
            ..tick()
        },
        Tick {
            id: "minecraft:Water",
            ..tick()
        },
        Tick {
            priority: 4,
            ..tick()
        },
        Tick {
            at: [-17, 0, 0],
            ..tick()
        },
    ] {
        assert!(matches!(
            ticks(POSITION, "fluid_ticks", &[invalid]),
            Err(Error::Entry { index: 0, .. })
        ));
    }
    assert!(matches!(
        ticks(
            POSITION,
            "block_ticks",
            &[
                tick(),
                Tick {
                    delay: 99,
                    ..tick()
                }
            ]
        ),
        Err(Error::Entry { index: 1, .. })
    ));
}

#[test]
fn structure_owners_must_be_local_and_references_unique_within_radius() {
    let mut valid = structures();
    let start = Tag::Compound(Compound::from([
        ("ChunkX".into(), Tag::Int(-1)),
        ("ChunkZ".into(), Tag::Int(0)),
        ("references".into(), Tag::Int(0)),
        (
            "Children".into(),
            Tag::List(TagType::Compound, vec![Tag::Compound(Compound::new())]),
        ),
    ]));
    let entries = |value| Tag::Compound(Compound::from([("minecraft:igloo".into(), value)]));
    valid.insert("starts".into(), entries(start));
    let owner = i64::from(u32::MAX);
    valid.insert(
        "References".into(),
        entries(Tag::LongArray(vec![owner, 7, -(8_i64 << 32)])),
    );
    structures::validate(POSITION, &valid).unwrap();
    assert!(structures::validate([0, 0], &valid).is_err());
    for refs in [vec![owner, owner], vec![8], vec![9_i64 << 32]] {
        valid.insert("References".into(), entries(Tag::LongArray(refs)));
        assert!(structures::validate(POSITION, &valid).is_err());
    }
}

fn shorter(
    dimension: Dimension,
    skylight: bool,
    max: i64,
    marks: &[[i32; 3]],
) -> Result<Document, Error> {
    let cells = vec![0_u8; 65_536];
    let mut surface = [0; 37];
    surface[0] = max;
    let maps = terrain::Heightmaps {
        world_surface: surface,
        ocean_floor: [0; 37],
        motion_blocking: [0; 37],
        motion_blocking_no_leaves: [0; 37],
    };
    let mut light: [_; light::SECTIONS_256] = std::array::from_fn(|_| light::Section::default());
    light[0].block = Some(Box::new([0xab; 2048]));
    if skylight {
        light[17].sky = Some(Box::new([0xff; 2048]));
    }
    let marks = updates_for(dimension, POSITION, marks)?;
    encode_dimension(
        dimension,
        Input {
            terrain: terrain::Input {
                position: POSITION,
                blocks: &cells,
                biomes: &cells,
                heightmaps: &maps,
                updates: &marks,
            },
            structures: structures(),
            light: &light,
            last_update: 1,
            inhabited_time: 0,
            block_entities: vec![],
            block_ticks: &[],
            fluid_ticks: &[],
        },
        |_| Some(State::new("minecraft:air")),
        |_| Some("minecraft:the_end"),
    )
}

#[test]
fn short_dimensions_use_native_marks_heights_and_boundary_light() {
    let marks = [[-1, 0, 0], [-16, 255, 15], [-1, 0, 0]];
    for dimension in [Dimension::Nether, Dimension::End] {
        let sky = dimension == Dimension::End;
        let saved = shorter(dimension, sky, 256, &marks).unwrap();
        assert_eq!(saved.root["yPos"], Tag::Int(0));
        let lists = saved.root["PostProcessing"].as_list().unwrap();
        assert_eq!(lists.len(), 16);
        assert_eq!(
            lists[0].as_list().unwrap(),
            [Tag::Short(15), Tag::Short(15)]
        );
        assert_eq!(lists[15].as_list().unwrap(), [Tag::Short(4080)]);
        let sections = saved.root["sections"].as_list().unwrap();
        assert_eq!(sections.len(), 17 + usize::from(sky));
        assert_eq!(sections[0].as_compound().unwrap()["Y"], Tag::Byte(-1));
        if sky {
            assert_eq!(sections[17].as_compound().unwrap()["Y"], Tag::Byte(16));
        }
        for y in [-1, 256] {
            assert!(shorter(dimension, sky, 0, &[[-1, y, 0]]).is_err());
        }
        assert!(shorter(dimension, sky, 257, &marks).is_err());
    }
    assert!(matches!(
        shorter(Dimension::Nether, true, 0, &[]),
        Err(Error::Field("SkyLight"))
    ));
    assert!(shorter(Dimension::Overworld, true, 0, &[]).is_err());
}
