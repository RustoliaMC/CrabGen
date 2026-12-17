mod vectors;

use super::*;
use crabgen_nbt::{Compound, Document, Limits, Tag, TagType, encode_gzip};
use serde_json::json;

fn registry() -> BlockRegistry {
    BlockRegistry::from_report(&json!({
        "minecraft:test": {
            "properties": {"facing": ["north", "east", "south", "west"]},
            "states": [
                {"id": 0, "default": true, "properties": {"facing":"north"}},
                {"id": 1, "properties": {"facing":"east"}},
                {"id": 2, "properties": {"facing":"south"}},
                {"id": 3, "properties": {"facing":"west"}}
            ]
        }
    }))
    .unwrap()
}

fn decode_root(root: Compound) -> Result<Template, Error> {
    let bytes = encode_gzip(
        &Document {
            root,
            ..Document::default()
        },
        Limits::default(),
    )?;
    Template::decode(&bytes, &registry())
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_DATA"]
fn versioned_loaders_check_cache_and_registry() {
    let old = DataPack::open_for(std::env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let new = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&old).unwrap();
    let id = "minecraft:igloo/top";
    assert!(templates::Template::load(&old, &blocks, id).is_ok());
    assert_eq!(blocks.data_version(), Some(old.data_version()));
    let path = "data/minecraft/structure/igloo/top.nbt";
    assert!(matches!(
        Template::decode(&new.bytes(path).unwrap(), &blocks),
        Err(Error::Registry)
    ));
    let newer = BlockRegistry::load(&new).unwrap();
    assert!(matches!(
        templates::Template::decode(&old.bytes(path).unwrap(), &newer, old.data_version()),
        Err(Error::Registry)
    ));
    assert!(matches!(
        Template::load(&old, &blocks, id),
        Err(Error::Field("DataVersion"))
    ));
    assert!(matches!(
        Template::load(&new, &blocks, id),
        Err(Error::Registry)
    ));
}

fn triple(pos: [i32; 3]) -> Tag {
    Tag::List(TagType::Int, pos.map(Tag::Int).to_vec())
}

fn state(facing: &str) -> Tag {
    let props = Compound::from([("facing".into(), Tag::String(facing.into()))]);
    Tag::Compound(Compound::from([
        ("id".into(), Tag::String("minecraft:test".into())),
        ("properties".into(), Tag::Compound(props)),
    ]))
}

fn palette() -> Tag {
    Tag::List(TagType::Compound, vec![state("north")])
}

fn metadata() -> Compound {
    Compound::from([
        ("name".into(), Tag::String("marker".into())),
        ("data".into(), Tag::LongArray(vec![i64::MIN, 1, 2])),
    ])
}

fn block(index: i32, pos: [i32; 3]) -> Tag {
    Tag::Compound(Compound::from([
        ("pos".into(), triple(pos)),
        ("state".into(), Tag::Int(index)),
        ("nbt".into(), Tag::Compound(metadata())),
    ]))
}

fn root() -> Compound {
    Compound::from([
        ("DataVersion".into(), Tag::Int(DATA_VERSION)),
        ("size".into(), triple([2, 3, 4])),
        ("palette".into(), palette()),
        (
            "blocks".into(),
            Tag::List(TagType::Compound, vec![block(0, [1, 2, 3])]),
        ),
        ("entities".into(), Tag::List(TagType::End, Vec::new())),
    ])
}

#[test]
fn gzip_retains_alternate_palettes_and_raw_metadata() {
    let mut root = root();
    let initial = root.remove("palette").unwrap();
    let second = Tag::List(TagType::Compound, vec![state("east")]);
    root.insert(
        "palettes".into(),
        Tag::List(TagType::List, vec![initial, second]),
    );
    let pos = Tag::List(
        TagType::Double,
        [0.75, 1.0, -0.25].map(Tag::Double).to_vec(),
    );
    let entity = Tag::Compound(Compound::from([
        ("pos".into(), pos),
        ("blockPos".into(), triple([0, 1, -1])),
        ("nbt".into(), Tag::Compound(metadata())),
    ]));
    root.insert(
        "entities".into(),
        Tag::List(TagType::Compound, vec![entity]),
    );
    let bytes = encode_gzip(
        &Document {
            root,
            ..Document::default()
        },
        Limits::default(),
    )
    .unwrap();
    let template = Template::decode(&bytes, &registry()).unwrap();
    assert_eq!(template.size(), [2, 3, 4]);
    assert_eq!(
        template.palettes(),
        &[vec![StateId::new(0)], vec![StateId::new(1)]]
    );
    assert_eq!(template.blocks()[0].nbt.as_ref(), Some(&metadata()));
    assert_eq!(
        template.entities()[0],
        Entity {
            position: [0.75, 1.0, -0.25],
            block_position: [0, 1, -1],
            nbt: metadata()
        }
    );
    assert!(Template::decode(&bytes[..bytes.len() - 1], &registry()).is_err());
}

#[test]
fn rejects_duplicate_blocks_invalid_indices_and_positions() {
    for blocks in [
        vec![block(-1, [0; 3])],
        vec![block(1, [0; 3])],
        vec![block(0, [-1, 0, 0])],
        vec![block(0, [0, 3, 0])],
        vec![block(0, [1; 3]), block(0, [1; 3])],
    ] {
        let mut root = root();
        root.insert("blocks".into(), Tag::List(TagType::Compound, blocks));
        assert!(decode_root(root).is_err());
    }
}

#[test]
fn rejects_inconsistent_palettes_and_other_versions() {
    for (key, value) in [
        ("DataVersion", Tag::Int(DATA_VERSION - 1)),
        ("palette", Tag::List(TagType::Compound, vec![state("up")])),
        ("palettes", Tag::List(TagType::List, vec![palette()])),
        ("size", triple([0, 1, 2])),
        ("entities", Tag::List(TagType::Byte, vec![])),
    ] {
        let mut root = root();
        root.insert(key.into(), value);
        assert!(decode_root(root).is_err());
    }
    let mut root = root();
    root.remove("palette");
    let extra = Tag::List(TagType::Compound, vec![state("north"), state("east")]);
    root.insert(
        "palettes".into(),
        Tag::List(TagType::List, vec![palette(), extra]),
    );
    assert!(decode_root(root).is_err());
}

#[test]
fn mirror_precedes_rotation_for_points_and_states() {
    let transform = Transform {
        origin: [-117, 64, 231],
        pivot: [3, 7, -11],
        mirror: Mirror::LeftRight,
        rotation: Rotation::Clockwise90,
    };
    assert_eq!(transform.block([5, -4, 9]).unwrap(), [-116, 60, 222]);
    let point = transform.point([5.75, -4.25, 9.125]).unwrap();
    assert_eq!(
        point.map(f64::to_bits),
        [-115.875, 59.75, 222.75].map(f64::to_bits)
    );
    assert_eq!(
        transform.state(&registry(), StateId::new(0)).unwrap(),
        StateId::new(3)
    );
    assert!(transform.state(&registry(), StateId::new(4)).is_err());
}

#[test]
fn bounds_enclose_every_block_and_match_rotated_dimensions() {
    for mirror in [Mirror::None, Mirror::LeftRight, Mirror::FrontBack] {
        for rotation in [
            Rotation::None,
            Rotation::Clockwise90,
            Rotation::Clockwise180,
            Rotation::Counterclockwise90,
        ] {
            let transform = Transform {
                origin: [-7, -3, 11],
                pivot: [2, 0, -4],
                mirror,
                rotation,
            };
            let bounds = transform.bounds([2, 3, 4]).unwrap();
            let mut min = [i32::MAX; 3];
            let mut max = [i32::MIN; 3];
            for x in 0..2 {
                for y in 0..3 {
                    for z in 0..4 {
                        let pos = transform.block([x, y, z]).unwrap();
                        min = std::array::from_fn(|i| min[i].min(pos[i]));
                        max = std::array::from_fn(|i| max[i].max(pos[i]));
                    }
                }
            }
            assert_eq!(bounds, Bounds { min, max });
        }
    }
}

#[test]
fn transform_checks_overflow_and_nonpositive_sizes() {
    let transform = Transform {
        origin: [i32::MAX, 0, 0],
        ..Transform::default()
    };
    assert!(matches!(transform.block([1, 0, 0]), Err(Error::Overflow)));
    assert!(transform.bounds([2, 1, 1]).is_err());
    assert!(transform.bounds([0, 1, 1]).is_err());
    assert!(transform.bounds([1, 1, i32::MIN]).is_err());
    assert!(transform.point([f64::NAN, 0.0, 0.0]).is_err());
}
