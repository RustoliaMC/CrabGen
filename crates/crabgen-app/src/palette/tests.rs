//! Synthetic Java 26.4 section containers. Hand-crafted words exercise bit order
//! and ignored padding independently of the encoder.

use super::*;
use crabgen_nbt::{Document, Limits, decode, encode};

fn entries(count: usize) -> Vec<State> {
    (0..count)
        .map(|index| State::new(format!("minecraft:state_{index}")))
        .collect()
}

fn container(count: usize, data: Option<Vec<i64>>) -> Tag {
    let palette = entries(count)
        .into_iter()
        .map(|state| Tag::String(state.id))
        .collect();
    let mut fields = Compound::from([("palette".to_owned(), Tag::List(TagType::String, palette))]);
    if let Some(words) = data {
        fields.insert("data".to_owned(), Tag::LongArray(words));
    }
    Tag::Compound(fields)
}

#[test]
fn uniform_sections_have_no_long_array() {
    for kind in [Kind::BlockStates, Kind::Biomes] {
        let input = container(1, None);
        let palette = Palette::decode(&input, kind).unwrap();
        assert_eq!(palette.kind(), kind);
        assert_eq!(palette.entries(), entries(1));
        assert_eq!(palette.states().len(), 4096);
        assert!(
            palette
                .states()
                .all(|state| state.id == "minecraft:state_0")
        );
        assert_eq!(palette.state(4095), palette.state(0));
        assert_eq!(palette.state(4096), None);
        assert_eq!(palette.encode(), input);
    }
}

#[test]
fn signed_longs_and_distinct_minimum_widths() {
    let mut words = vec![0; 64];
    words[0] = i64::MIN + 1;
    words[63] = -1;
    let biomes = container(2, Some(words));
    let palette = Palette::decode(&biomes, Kind::Biomes).unwrap();
    let ids = palette.indices();
    assert_eq!(ids[0], 1);
    assert_eq!(ids[1], 0);
    assert_eq!(ids[63], 1);
    assert_eq!(ids[64], 0);
    assert!(ids[4032..].iter().all(|i| *i == 1));
    assert_eq!(palette.encode(), biomes);
    assert_eq!(
        Palette::decode(&biomes, Kind::BlockStates),
        Err(Error::WordCount {
            expected: 256,
            actual: 64
        })
    );
    let mut words = vec![0; 256];
    words[0] = i64::MIN + 0x3210;
    words[1] = -1;
    let blocks = container(16, Some(words));
    let palette = Palette::decode(&blocks, Kind::BlockStates).unwrap();
    assert_eq!(palette.indices()[..4], [0, 1, 2, 3]);
    assert_eq!(palette.indices()[15], 8);
    assert_eq!(palette.indices()[16..32], [15; 16]);
    assert_eq!(palette.encode(), blocks);
}

#[test]
fn five_bit_packing_skips_word_and_tail_padding() {
    // Exactly 12 cells fit in each long and 4 remain in word 342.
    let mut words = vec![0; 342];
    words[0] = (0xf000_0000_0000_0000_u64 | (16 << 55) | (5 << 5) | 1).cast_signed();
    words[1] = 11;
    words[341] = (-1_i64 << 20) | (13 << 15);
    let input = container(17, Some(words.clone()));
    let palette = Palette::decode(&input, Kind::BlockStates).unwrap();
    assert_eq!(palette.indices()[..2], [1, 5]);
    assert_eq!(palette.indices()[11..13], [16, 11]);
    assert_eq!(palette.indices()[4095], 13);
    words[0] &= 0x0fff_ffff_ffff_ffff;
    words[341] = 13 << 15;
    assert_eq!(palette.encode(), container(17, Some(words)));
}

#[test]
fn block_properties_use_mixed_list_wrappers() {
    let stone = Tag::Compound(Compound::from([(
        String::new(),
        Tag::String("minecraft:stone".into()),
    )]));
    let properties = Tag::Compound(Compound::from([
        ("waterlogged".into(), Tag::String("false".into())),
        ("facing".into(), Tag::String("north".into())),
    ]));
    let bud = Tag::Compound(Compound::from([
        (
            "id".into(),
            Tag::String("minecraft:small_amethyst_bud".into()),
        ),
        ("properties".into(), properties),
    ]));
    let input = Tag::Compound(Compound::from([
        (
            "palette".into(),
            Tag::List(TagType::Compound, vec![stone, bud]),
        ),
        ("data".into(), Tag::LongArray(vec![1; 256])),
    ]));
    let palette = Palette::decode(&input, Kind::BlockStates).unwrap();
    assert_eq!(
        palette.state(0).unwrap().to_string(),
        "minecraft:small_amethyst_bud[facing=north,waterlogged=false]"
    );
    assert_eq!(palette.state(1).unwrap().id, "minecraft:stone");
    assert_eq!(palette.encode(), input);
    assert!(Palette::decode(&input, Kind::Biomes).is_err());
    let named = Tag::Compound(Compound::from([(
        "id".into(),
        Tag::String("minecraft:stone".into()),
    )]));
    let wrapper = Tag::Compound(Compound::from([(
        "palette".into(),
        Tag::List(TagType::Compound, vec![named]),
    )]));
    let single = Palette::decode(&wrapper, Kind::BlockStates).unwrap();
    let canonical = single.encode();
    assert_eq!(
        canonical.as_compound().unwrap()["palette"],
        Tag::List(TagType::String, vec![Tag::String("minecraft:stone".into())])
    );
}

#[test]
fn round_trip_all_widths_through_binary_nbt() {
    for kind in [Kind::BlockStates, Kind::Biomes] {
        for count in [
            1, 2, 3, 4, 5, 8, 9, 16, 17, 32, 33, 64, 65, 128, 129, 256, 257, 512, 513, 1024, 1025,
            2048, 2049, 4096,
        ] {
            let indices = (0..4096_u16).map(|n| n % count).collect();
            let palette = Palette::new(kind, entries(usize::from(count)), indices).unwrap();
            let mut doc = Document::default();
            doc.root.insert("section".into(), palette.encode());
            let bytes = encode(&doc, Limits::default()).unwrap();
            let copy = decode(&bytes, Limits::default()).unwrap();
            let result = Palette::decode(&copy.root["section"], kind).unwrap();
            assert_eq!(palette, result);
        }
    }
}

#[test]
fn bad_lengths_and_references_are_rejected() {
    let kind = Kind::BlockStates;
    for n in [0, CELLS + 1] {
        assert_eq!(
            Palette::decode(&container(n, None), kind),
            Err(Error::EntryCount(n))
        );
    }
    for n in [255, 257] {
        assert_eq!(
            Palette::decode(&container(2, Some(vec![0; n])), kind),
            Err(Error::WordCount {
                expected: 256,
                actual: n
            })
        );
    }
    assert_eq!(
        Palette::new(kind, entries(1), vec![0; 64]),
        Err(Error::CellCount(64))
    );
    let mut words = vec![0; 256];
    words[255] = i64::MIN;
    assert_eq!(
        Palette::decode(&container(2, Some(words)), kind),
        Err(Error::InvalidIndex {
            cell: 4095,
            index: 8
        })
    );
    for field in [
        container(2, None),
        container(1, Some(vec![])),
        Tag::Int(3),
        Tag::Compound(Compound::new()),
    ] {
        assert!(Palette::decode(&field, kind).is_err());
    }
}

#[test]
fn malformed_entries_fail_without_losing_fields() {
    let id = Tag::String("minecraft:stone".into());
    for (element, entry) in [
        (TagType::String, Tag::String(String::new())),
        (TagType::Compound, id.clone()),
        (TagType::Compound, Tag::Compound(Compound::new())),
        (
            TagType::Compound,
            Tag::Compound(Compound::from([(String::new(), Tag::Int(0))])),
        ),
        (
            TagType::Compound,
            Tag::Compound(Compound::from([
                (String::new(), id.clone()),
                ("properties".into(), Tag::Compound(Compound::new())),
            ])),
        ),
        (
            TagType::Compound,
            Tag::Compound(Compound::from([
                ("id".into(), id.clone()),
                (
                    "properties".into(),
                    Tag::Compound(Compound::from([("value".into(), Tag::Int(4))])),
                ),
            ])),
        ),
        (
            TagType::Compound,
            Tag::Compound(Compound::from([
                ("id".into(), id),
                ("unknown".into(), Tag::Int(4)),
            ])),
        ),
    ] {
        let container = Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(element, vec![entry]),
        )]));
        assert_eq!(
            Palette::decode(&container, Kind::BlockStates),
            Err(Error::InvalidEntry(0))
        );
    }
}
