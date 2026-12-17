//! A standalone package consumer with only crabgen-anvil as a dependency.
use crabgen_anvil::{ChunkPos, Compression, Limits, Recovery, Region, RegionEdit, RegionWriter};
use std::{env, error::Error, fs, path::PathBuf};

const CODECS: [Compression; 4] = [
    Compression::Gzip,
    Compression::Zlib,
    Compression::None,
    Compression::Lz4,
];

fn pos(slot: u8) -> ChunkPos {
    ChunkPos::new(-32 + i32::from(slot), 32)
}

// Small compressible blocks for inline streams, deterministic noise for MCC.
fn payload(slot: u8) -> Vec<u8> {
    if slot < 4 {
        return vec![slot; 130_001];
    }
    let mut n = 137_u32 + u32::from(slot);
    (0..1_100_001)
        .map(|_| {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            n.to_le_bytes()[0]
        })
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(env::args_os().nth(1).ok_or("supply a new directory")?);
    fs::create_dir(&root)?;
    let path = root.join(pos(0).region().file_name());
    let mut builder = RegionWriter::create(&path)?;
    for slot in 0..8 {
        let codec = CODECS[usize::from(slot % 4)];
        let data = match slot {
            0 | 4 => payload(9),
            6 => payload(0),
            _ => payload(slot),
        };
        builder.write(pos(slot), u32::from(slot), codec, &data)?;
    }
    builder.write(pos(8), 8, Compression::Zlib, b"delete from copy")?;
    builder.write(pos(9), 9, Compression::None, &payload(9))?;
    builder.finish()?;
    let limits = Limits::default();
    let mut edit = RegionEdit::open(&path, limits)?;
    for slot in [0, 4, 6] {
        edit.write(
            pos(slot),
            u32::from(slot),
            CODECS[usize::from(slot % 4)],
            &payload(slot),
        )?;
    }
    assert!(edit.delete(pos(9))?);
    let prepared = edit.prepare()?;
    assert_eq!(prepared.report().records, 9);
    assert_eq!(prepared.commit()?.writes, 3);
    assert_eq!(RegionEdit::recover(&path)?, Recovery::Clean);
    let mut reader = Region::open(&path)?;
    reader.audit_sidecars()?;
    for slot in 0..8 {
        let entry = reader.entry(pos(slot))?.ok_or("missing slot")?;
        assert_eq!(entry.external, slot >= 4);
        assert_eq!(entry.compression, CODECS[usize::from(slot % 4)]);
        assert!(reader.read(pos(slot), limits)?.ok_or("missing record")? == payload(slot));
    }
    Ok(())
}
