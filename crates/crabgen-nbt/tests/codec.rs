//! Byte-level wire compatibility, invalid inputs and per-document budgets.

use crabgen_nbt::{
    Compound, Document, ErrorKind, Limits, Tag, TagType, decode, decode_gzip, encode, encode_gzip,
};

fn single(tag: Tag) -> Document {
    Document {
        name: String::new(),
        root: Compound::from([(String::new(), tag)]),
    }
}

fn sample() -> Document {
    let tags = [
        Tag::Byte(-1),
        Tag::Short(i16::MIN),
        Tag::Int(i32::MAX),
        Tag::Long(i64::MIN),
        Tag::Float(-1.25),
        Tag::Double(f64::INFINITY),
        Tag::ByteArray(vec![0, 128, 255]),
        Tag::String("crab\0🦀".into()),
        Tag::List(
            TagType::Compound,
            vec![
                Tag::Compound(Compound::from([(
                    String::new(),
                    Tag::String("stone".into()),
                )])),
                Tag::Compound(Compound::from([("id".into(), Tag::String("水".into()))])),
            ],
        ),
        Tag::Compound(Compound::new()),
        Tag::IntArray(vec![-1, 0, i32::MAX]),
        Tag::LongArray(vec![i64::MIN, -7, i64::MAX]),
        Tag::List(TagType::End, vec![]),
        Tag::List(TagType::List, vec![Tag::List(TagType::Short, vec![])]),
        Tag::ByteArray(vec![]),
        Tag::IntArray(vec![]),
        Tag::LongArray(vec![]),
    ];
    let root = tags
        .into_iter()
        .enumerate()
        .map(|(i, tag)| (format!("k{i}"), tag))
        .collect();
    Document {
        name: "root".to_owned(),
        root,
    }
}

#[test]
fn all_types_round_trip_and_prefixes_fail() {
    let limits = Limits::default();
    let document = sample();
    let bytes = encode(&document, limits).unwrap();
    assert_eq!(decode(&bytes, limits).unwrap(), document);
    for end in 0..bytes.len() {
        let error = decode(&bytes[..end], limits).unwrap_err();
        assert!(error.offset <= end);
    }
}

#[test]
fn numeric_values_are_big_endian_and_width_preserving() {
    let raw = [
        10, 0, 0, 1, 0, 1, b'a', 0xff, 2, 0, 1, b'b', 0x80, 0x00, 3, 0, 1, b'c', 0x12, 0x34, 0x56,
        0x78, 4, 0, 1, b'd', 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 5, 0, 1, b'e', 0x7f,
        0xc0, 0x00, 0x55, 6, 0, 1, b'f', 0x80, 0, 0, 0, 0, 0, 0, 0, 11, 0, 1, b'g', 0, 0, 0, 1,
        0xff, 0xff, 0xff, 0xfe, 12, 0, 1, b'h', 0, 0, 0, 1, 0x80, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let limits = Limits::default();
    let doc = decode(&raw, limits).unwrap();
    assert_eq!(doc.root["a"].as_byte(), Some(-1));
    assert_eq!(doc.root["a"].as_int(), None);
    assert_eq!(doc.root["b"], Tag::Short(i16::MIN));
    assert_eq!(doc.root["c"].as_int(), Some(0x1234_5678));
    assert_eq!(doc.root["d"].as_long(), Some(0x0123_4567_89ab_cdef));
    assert!(matches!(doc.root["e"], Tag::Float(f) if f.is_nan()));
    assert!(matches!(doc.root["f"], Tag::Double(d) if d.is_sign_negative()));
    assert_eq!(doc.root["g"], Tag::IntArray(vec![-2]));
    assert_eq!(doc.root["h"], Tag::LongArray(vec![i64::MIN]));
    // Bitwise identity also checks the NaN payload and the sign of zero.
    assert_eq!(encode(&doc, limits).unwrap(), raw);
}

#[test]
fn java_modified_utf8_handles_null_and_surrogate_pairs() {
    // Generated with Java 25 DataOutputStream.writeUTF for the three strings.
    let raw = [
        10, 0, 2, 0xc0, 0x80, 8, 0, 2, 0xc3, 0xa9, 0, 9, 0xe6, 0xb0, 0xb4, 0xed, 0xa0, 0xbe, 0xed,
        0xb6, 0x80, 0,
    ];
    let limits = Limits::default();
    let doc = decode(&raw, limits).unwrap();
    assert_eq!(doc.name, "\0");
    assert_eq!(doc.root["é"].as_str(), Some("水🦀"));
    assert_eq!(encode(&doc, limits).unwrap(), raw);
    let doc = single(Tag::String("水".repeat(21_845)));
    let bytes = encode(&doc, limits).unwrap();
    assert_eq!(decode(&bytes, limits).unwrap(), doc);
    let too_long = single(Tag::String("\0".repeat(32_768)));
    assert!(matches!(
        encode(&too_long, limits).unwrap_err().kind,
        ErrorKind::InvalidLength
    ));
}

#[test]
fn malformed_text_never_inserts_replacement_characters() {
    for invalid in [
        &[0][..],
        &[0xc1, 0x80],
        &[0xe0, 0x80, 0x80],
        &[0x80],
        &[0xc2, 0x41],
        &[0xed, 0xa0, 0xbe],
        &[0xed, 0xb6, 0x80],
        &[0xe2, 0x80],
        "🦀".as_bytes(),
    ] {
        let mut raw = vec![10, 0, u8::try_from(invalid.len()).unwrap()];
        raw.extend_from_slice(invalid);
        raw.push(0);
        let error = decode(&raw, Limits::default()).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::InvalidText));
        assert_eq!(error.offset, 3);
    }
}

#[test]
fn rejects_wrong_ids_duplicates_and_junk() {
    let error = |bytes: &[u8]| decode(bytes, Limits::default()).unwrap_err().kind;
    assert!(matches!(error(&[1, 0, 0, 0]), ErrorKind::InvalidRoot));
    assert!(matches!(
        error(&[10, 0, 0, 200]),
        ErrorKind::UnknownType(200)
    ));
    assert!(matches!(error(&[10, 0, 0, 0, 1]), ErrorKind::TrailingData));
    let duplicate = [10, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0];
    assert!(matches!(error(&duplicate), ErrorKind::DuplicateName));
    let end_list = [10, 0, 0, 9, 0, 0, 0, 0, 0, 0, 1, 0];
    assert!(matches!(error(&end_list), ErrorKind::InvalidList));
    let mixed = single(Tag::List(TagType::Int, vec![Tag::Int(1), Tag::Long(2)]));
    assert!(matches!(
        encode(&mixed, Limits::default()).unwrap_err().kind,
        ErrorKind::InvalidList
    ));
}

#[test]
fn rejects_negative_and_impossible_lengths() {
    for kind in [7, 9, 11, 12] {
        for count in [-1, i32::MIN, i32::MAX] {
            let mut data = vec![10, 0, 0, kind, 0, 0];
            if kind == 9 {
                data.push(1);
            }
            data.extend_from_slice(&count.to_be_bytes());
            assert!(decode(&data, Limits::default()).is_err());
        }
    }
}

#[test]
fn limits_include_root_and_list_elements_in_both_directions() {
    let doc = single(Tag::List(TagType::Long, vec![Tag::Long(8), Tag::Long(9)]));
    let mut limits = Limits {
        max_depth: 2,
        max_tags: 4,
        ..Limits::default()
    };
    let raw = encode(&doc, limits).unwrap();
    limits.max_bytes = raw.len();
    assert_eq!(decode(&raw, limits).unwrap(), doc);
    assert_eq!(encode(&doc, limits).unwrap(), raw);
    for tight in [
        Limits {
            max_depth: 1,
            ..limits
        },
        Limits {
            max_tags: 3,
            ..limits
        },
        Limits {
            max_bytes: raw.len() - 1,
            ..limits
        },
    ] {
        assert!(decode(&raw, tight).is_err());
        assert!(encode(&doc, tight).is_err());
    }
}

#[test]
fn hard_depth_limit_cannot_be_raised_by_caller() {
    let mut bytes = [10, 0, 0].repeat(128);
    bytes.extend([0; 128]);
    let limits = Limits {
        max_depth: usize::MAX,
        ..Limits::default()
    };
    let doc = decode(&bytes, limits).unwrap();
    assert_eq!(encode(&doc, limits).unwrap(), bytes);
    let excessive = [10, 0, 0].repeat(10_000);
    assert!(matches!(
        decode(&excessive, limits).unwrap_err().kind,
        ErrorKind::DepthLimit
    ));
    let mut lists = vec![10, 0, 0, 9, 0, 0];
    lists.extend([9, 0, 0, 0, 1].repeat(10_000));
    assert!(matches!(
        decode(&lists, limits).unwrap_err().kind,
        ErrorKind::DepthLimit
    ));
}

#[test]
fn gzip_checks_checksum_size_and_single_member() {
    let limits = Limits::default();
    let doc = single(Tag::ByteArray(vec![0; 100_000]));
    let bytes = encode_gzip(&doc, limits).unwrap();
    assert_eq!(decode_gzip(&bytes, limits).unwrap(), doc);
    let exact = Limits {
        max_bytes: encode(&doc, limits).unwrap().len(),
        max_compressed_bytes: bytes.len(),
        ..limits
    };
    assert_eq!(encode_gzip(&doc, exact).unwrap(), bytes);
    assert_eq!(decode_gzip(&bytes, exact).unwrap(), doc);
    let cap = Limits {
        max_bytes: 1000,
        ..limits
    };
    assert!(matches!(
        decode_gzip(&bytes, cap).unwrap_err().kind,
        ErrorKind::ByteLimit
    ));
    let cap = Limits {
        max_compressed_bytes: bytes.len() - 1,
        ..limits
    };
    assert!(matches!(
        decode_gzip(&bytes, cap).unwrap_err().kind,
        ErrorKind::CompressedLimit
    ));
    assert!(matches!(
        encode_gzip(&doc, cap).unwrap_err().kind,
        ErrorKind::CompressedLimit
    ));
    assert!(matches!(
        decode_gzip(&bytes.repeat(2), limits).unwrap_err().kind,
        ErrorKind::TrailingData
    ));
    assert!(decode_gzip(&bytes[..bytes.len() - 1], limits).is_err());
    let mut invalid = bytes;
    let checksum_offset = invalid.len() - 8;
    invalid[checksum_offset] ^= 1;
    let err = decode_gzip(&invalid, limits).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::Gzip(_)));
    assert!(std::error::Error::source(&err).is_some());
}

#[test]
fn mutated_inputs_fail_or_produce_stable_encodings() {
    let limits = Limits::default();
    let original = encode(&sample(), limits).unwrap();
    for i in 0..original.len() {
        for pattern in [0x01, 0x80, 0xff] {
            let mut candidate = original.clone();
            candidate[i] ^= pattern;
            if let Ok(document) = decode(&candidate, limits) {
                let canonical = encode(&document, limits).unwrap();
                let restored = decode(&canonical, limits).unwrap();
                assert_eq!(encode(&restored, limits).unwrap(), canonical);
            }
        }
    }
}
