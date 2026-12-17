//! Format fixtures use independently constructed binary headers and pilot-compatible data.

use super::*;
use std::fs;
use tempfile::{TempDir, tempdir};

#[test]
fn parse_region_names_without_opening_files() {
    for (x, z) in [(-2, 0), (0, 1), (i32::MIN / 32, i32::MAX / 32)] {
        let key = RegionPos::new(x, z).unwrap();
        let path = Path::new("unused").join(key.file_name());
        assert_eq!(RegionPos::parse(&path).unwrap(), key);
    }
    for name in [
        "r.-0.0.mca",
        "r.01.2.mca",
        "r.1.z.mca",
        "r.0.67108864.mca",
        "c.0.0.mcc",
    ] {
        assert!(RegionPos::parse(Path::new(name)).is_err());
    }
}

const ORIGIN: ChunkPos = ChunkPos::new(0, 0);
const ALL: [Compression; 4] = [
    Compression::Gzip,
    Compression::Zlib,
    Compression::None,
    Compression::Lz4,
];

fn output() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("r.0.0.mca");
    (dir, path)
}

#[test]
fn signed_coordinates_and_slots() {
    for (axis, region, local) in [
        (-33, -2, 31),
        (-32, -1, 0),
        (-1, -1, 31),
        (0, 0, 0),
        (31, 0, 31),
        (32, 1, 0),
        (i32::MIN, i32::MIN / 32, 0),
        (i32::MAX, i32::MAX / 32, 31),
    ] {
        let pos = ChunkPos::new(axis, axis);
        assert_eq!(pos.region(), RegionPos::new(region, region).unwrap());
        assert_eq!(pos.slot(), local * 33);
        assert_eq!(pos.region().chunk(u16::try_from(pos.slot()).unwrap()), pos);
    }
}

#[test]
fn names_and_bounds_checked_before_creation() {
    let (dir, _path) = output();
    for name in [
        "r.1.2",
        "r.00.0.mca",
        "r.+3.0.mca",
        "r.-0.0.mca",
        "r.67108864.0.mca",
        "r.-67108865.0.mca",
        "r..0.mca",
        "r.0.0.mca.bak",
        "c.0.0.mcc",
    ] {
        let path = dir.path().join(name);
        assert!(matches!(
            RegionWriter::create(&path).unwrap_err().kind,
            ErrorKind::InvalidName
        ));
        assert!(!path.exists());
    }
}

#[test]
fn read_only_open_never_creates_or_writes() {
    let (_dir, path) = output();
    assert!(matches!(
        Region::open(&path).unwrap_err().kind,
        ErrorKind::Io(_)
    ));
    assert!(!path.exists());
    RegionWriter::create(&path).unwrap().finish().unwrap();
    let before = fs::read(&path).unwrap();
    assert_eq!(before, vec![0; 8192]);
    assert!(RegionWriter::create(&path).is_err());
    let mut region = Region::open(&path).unwrap();
    assert_eq!(region.pos(), ORIGIN.region());
    assert_eq!(region.free_sectors(), 0);
    assert_eq!(region.entries().count(), 0);
    assert_eq!(region.read(ORIGIN, Limits::default()).unwrap(), None);
    assert!(matches!(
        region.entry(ChunkPos::new(32, 0)).unwrap_err().kind,
        ErrorKind::WrongRegion
    ));
    assert_eq!(before, fs::read(path).unwrap());
}

#[test]
fn full_table_roundtrip_and_timestamps() {
    let dir = tempdir().unwrap();
    let region = ChunkPos::new(-1, 63).region();
    let path = dir.path().join(region.file_name());
    let mut writer = RegionWriter::create(&path).unwrap();
    for slot in (0..SLOTS).rev() {
        writer
            .write(
                region.chunk(slot),
                u32::MAX - u32::from(slot),
                ALL[usize::from(slot) % 4],
                &slot.to_be_bytes(),
            )
            .unwrap();
    }
    writer.finish().unwrap();
    let mut file = Region::open(path).unwrap();
    assert_eq!(file.entries().count(), 1024);
    for slot in 0..SLOTS {
        let pos = region.chunk(slot);
        let entry = file.entry(pos).unwrap().unwrap();
        assert_eq!(entry.pos, pos);
        assert_eq!(entry.sectors, 1);
        assert_eq!(entry.offset, 1025 - u32::from(slot));
        assert_eq!(entry.timestamp, u32::MAX - u32::from(slot));
        assert_eq!(entry.compression, ALL[usize::from(slot) % 4]);
        assert!(!entry.external);
        assert_eq!(
            file.read(pos, Limits::default()).unwrap().unwrap(),
            slot.to_be_bytes()
        );
    }
}

#[test]
fn invalid_writes_poison_writer() {
    for (pos, bytes) in [
        (ORIGIN, &b"a"[..]),
        (ChunkPos::new(-32, 0), b"x"),
        (ChunkPos::new(2, 2), b""),
    ] {
        let (_dir, path) = output();
        let mut writer = RegionWriter::create(&path).unwrap();
        writer
            .write(ORIGIN, 1, Compression::None, b"hello")
            .unwrap();
        assert!(writer.write(pos, 2, Compression::Zlib, bytes).is_err());
        assert!(matches!(
            writer.finish().unwrap_err().kind,
            ErrorKind::FailedWrite
        ));
    }
}

#[test]
fn sector_boundaries_and_oversized_payloads() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("r.-1.-1.mca");
    let mut writer = RegionWriter::create(&path).unwrap();
    let lengths = [4091, 4092, 255 * 4096 - 5, 255 * 4096 - 4];
    for (x, len) in (-4..=-1).zip(lengths) {
        writer
            .write(ChunkPos::new(x, -1), 11, Compression::None, &vec![42; len])
            .unwrap();
    }
    writer.finish().unwrap();
    let mut reader = Region::open(&path).unwrap();
    reader.audit_sidecars().unwrap();
    for ((x, len), sectors) in (-4..=-1).zip(lengths).zip([1, 2, 255, 1]) {
        let pos = ChunkPos::new(x, -1);
        let entry = reader.entry(pos).unwrap().unwrap();
        assert_eq!(entry.sectors, sectors);
        assert_eq!(entry.external, x == -1);
        assert_eq!(entry.stored_len, len as u64);
        assert_eq!(
            reader.read(pos, Limits::default()).unwrap().unwrap(),
            vec![42; len]
        );
    }
    let pos = ChunkPos::new(-1, -1);
    let err = reader
        .read_raw(
            pos,
            Limits {
                max_stored: 1024,
                ..Limits::default()
            },
        )
        .unwrap_err();
    assert!(matches!(err.kind, ErrorKind::StoredLimit));
    let external = dir.path().join("c.-1.-1.mcc");
    assert!(external.exists());
    fs::write(&external, b"shorter").unwrap();
    assert!(matches!(
        reader.read(pos, Limits::default()).unwrap_err().kind,
        ErrorKind::InvalidLength
    ));
    fs::remove_file(&external).unwrap();
    let err = Region::open(path).unwrap_err();
    assert_eq!(err.path, external);
    assert_eq!(err.pos, Some(pos));
}

#[test]
fn stale_sidecars_are_never_replaced_or_deleted() {
    for len in [16, 1 << 20] {
        let (dir, path) = output();
        let orphan = dir.path().join("c.0.0.mcc");
        fs::write(&orphan, b"user data").unwrap();
        let mut writer = RegionWriter::create(&path).unwrap();
        assert!(
            writer
                .write(ORIGIN, 0, Compression::None, &vec![0; len])
                .is_err()
        );
        assert_eq!(fs::read(&orphan).unwrap(), b"user data");
        drop(writer);
        fs::write(&path, [0; HEADER]).unwrap();
        let reader = Region::open(path).unwrap();
        assert!(matches!(
            reader.audit_sidecars().unwrap_err().kind,
            ErrorKind::StaleSidecar
        ));
    }
}

fn manual_region() -> Vec<u8> {
    let mut bytes = vec![0; 4 * 4096];
    bytes[..4].copy_from_slice(&[0, 0, 2, 1]);
    bytes[4096..4100].copy_from_slice(&[255, 0, 0, 7]);
    bytes[8192..8198].copy_from_slice(&[0, 0, 0, 2, 3, 88]);
    bytes
}

#[test]
fn manual_header_and_raw_copy() {
    let (_dir, path) = output();
    let original = manual_region();
    fs::write(&path, &original).unwrap();
    let mut region = Region::open(&path).unwrap();
    assert_eq!(region.free_sectors(), 1);
    let entry = region.entry(ORIGIN).unwrap().unwrap();
    assert_eq!(entry.timestamp, 0xff00_0007);
    assert_eq!(entry.stored_len, 1);
    let raw = region.read_raw(ORIGIN, Limits::default()).unwrap().unwrap();
    assert_eq!(raw, b"X");
    let (_dest, out) = output();
    let mut writer = RegionWriter::create(&out).unwrap();
    writer
        .write_raw(ORIGIN, entry.timestamp, entry.compression, &raw)
        .unwrap();
    writer.finish().unwrap();
    assert_eq!(fs::read(out).unwrap(), original[..12288]);
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn damaged_headers_and_overlaps_fail_without_repairs() {
    let (_dir, path) = output();
    for length in [0, 4096, 8191, 8193, 12287] {
        let bytes = vec![0; length];
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            Region::open(&path).unwrap_err().kind,
            ErrorKind::InvalidSize
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    for location in [
        [0, 0, 0, 1],
        [0, 0, 1, 1],
        [0, 0, 2, 0],
        [0, 0, 2, 3],
        [255, 255, 255, 255],
    ] {
        let mut bytes = manual_region();
        bytes[..4].copy_from_slice(&location);
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            Region::open(&path).unwrap_err().kind,
            ErrorKind::InvalidLocation
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    for offset in [2, 3] {
        let mut bytes = manual_region();
        bytes[3] = 2;
        bytes[4..8].copy_from_slice(&[0, 0, offset, 1]);
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            Region::open(&path).unwrap_err().kind,
            ErrorKind::Overlap(_)
        ));
    }
}

#[test]
fn malformed_lengths_and_unknown_codecs() {
    let (_dir, path) = output();
    for (len, code) in [
        (0_u32, 1),
        (1, 3),
        (4093, 3),
        (u32::MAX, 3),
        (2, 131),
        (2, 127),
    ] {
        let mut bytes = manual_region();
        bytes[8192..8196].copy_from_slice(&len.to_be_bytes());
        bytes[8196] = code;
        fs::write(&path, &bytes).unwrap();
        let err = Region::open(&path).unwrap_err();
        assert_eq!(err.pos, Some(ORIGIN));
        if code == 127 {
            assert!(matches!(err.kind, ErrorKind::UnsupportedCompression(127)));
        } else {
            assert!(matches!(err.kind, ErrorKind::InvalidLength));
        }
    }
}

#[test]
fn decoded_budget_applies_to_every_codec() {
    let message = vec![66; 128 * 1024 + 6];
    for compression in ALL {
        let payload = compression.encode(&message).unwrap();
        assert!(matches!(
            compression.decode(payload.clone(), message.len() - 1),
            Err(ErrorKind::DecodedLimit)
        ));
        assert_eq!(
            compression.decode(payload.clone(), message.len()).unwrap(),
            message
        );
        if compression != Compression::None {
            for n in [0, 1, 2, payload.len() / 2, payload.len() - 1] {
                assert!(
                    compression
                        .decode(payload[..n].to_vec(), message.len())
                        .is_err()
                );
            }
            let mut tampered = payload.clone();
            tampered[payload.len() / 2] ^= 0x40;
            assert!(compression.decode(tampered, message.len()).is_err());
            let mut trailing = payload;
            trailing.push(1);
            assert!(compression.decode(trailing, message.len()).is_err());
        }
    }
}

#[test]
fn dropping_an_unfinished_writer_never_looks_empty() {
    let (_dir, path) = output();
    let mut writer = RegionWriter::create(&path).unwrap();
    writer
        .write(ORIGIN, 0, Compression::None, &[0; 4091])
        .unwrap();
    drop(writer);
    assert!(matches!(
        Region::open(&path).unwrap_err().kind,
        ErrorKind::InvalidLocation
    ));
}

#[test]
fn external_compressed_payloads_are_bounded() {
    let (dir, path) = output();
    let mut region = manual_region();
    region[8192..8197].copy_from_slice(&[0, 0, 0, 1, 130]);
    fs::write(&path, region).unwrap();
    let payload = vec![42; 65536];
    let encoded = Compression::Zlib.encode(&payload).unwrap();
    fs::write(dir.path().join("c.0.0.mcc"), &encoded).unwrap();
    let mut file = Region::open(&path).unwrap();
    let limits = Limits {
        max_stored: encoded.len(),
        max_decoded: payload.len() - 1,
    };
    assert_eq!(file.read_raw(ORIGIN, limits).unwrap().unwrap(), encoded);
    assert!(matches!(
        file.read(ORIGIN, limits).unwrap_err().kind,
        ErrorKind::DecodedLimit
    ));
    assert_eq!(
        file.read(ORIGIN, Limits::default()).unwrap().unwrap(),
        payload
    );
}

#[test]
fn lz4_java_fixture() {
    // "CrabGen" repeated 201 times, encoded by LZ4BlockOutputStream in
    // lz4-java 1.12.1-mojang bundled with the stock Java 26.4 test server.
    let stream=b"LZ4Block\x26\x16\0\0\0\x7f\x05\0\0\x94\x5d\x83\x0d\x7fCrabGen\x07\0\xff\xff\xff\xff\xff\x65\x50abGenLZ4Block\x16\0\0\0\0\0\0\0\0\0\0\0\0";
    assert_eq!(
        Compression::Lz4.decode(stream.to_vec(), 1500).unwrap(),
        b"CrabGen".repeat(201)
    );
}
