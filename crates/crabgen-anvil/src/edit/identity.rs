//! Content identities include the full MCA (padding and unallocated space)
//! and each external payload. Journal keys are numeric slots, never paths.
use crate::{ChunkPos, Compression, Error, ErrorKind, Limits, Region, RegionPos, SECTOR, SLOTS};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(super) const MAIN: u16 = SLOTS;
pub(super) const MAX_REGION_BYTES: u64 = (0x00ff_ffff + 255) * SECTOR as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    pub len: u64,
    pub hash: [u8; 32],
}

impl Stamp {
    fn bytes(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len() as u64,
            hash: Sha256::digest(bytes).into(),
        }
    }
}

pub(super) type Files = BTreeMap<u16, Stamp>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Record {
    pub timestamp: u32,
    pub codec: Compression,
    pub external: bool,
    pub payload: Stamp,
}

impl Record {
    pub(super) fn replacement(timestamp: u32, codec: Compression, bytes: &[u8]) -> Self {
        Self {
            timestamp,
            codec,
            external: bytes.len() > SECTOR as usize * 255 - 5,
            payload: Stamp::bytes(bytes),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Target {
    pub path: PathBuf,
    pub pos: Option<ChunkPos>,
}

impl Target {
    pub(super) fn new(main: &Path, region: RegionPos, slot: u16) -> Self {
        let pos = (slot < MAIN).then(|| region.chunk(slot));
        let path = pos.map_or_else(|| main.to_owned(), |chunk| chunk.sidecar(main));
        Self { path, pos }
    }

    pub(super) fn changed(&self) -> Error {
        Error::new(&self.path, self.pos, ErrorKind::Changed)
    }

    // A changed length cannot trigger an unexpectedly large hash operation.
    pub(super) fn read(&self, limit: u64) -> Result<Option<Stamp>, Error> {
        let io_error = |err| Error::io(&self.path, self.pos, err);
        let meta = match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other.map_err(io_error)?,
        };
        if !meta.is_file() {
            return Err(Error::new(&self.path, self.pos, ErrorKind::InvalidFile));
        }
        let len = meta.len();
        if len == 0 || len > limit {
            return Err(self.changed());
        }
        let mut file = File::open(&self.path).map_err(io_error)?.take(len);
        let mut hash = Sha256::new();
        let mut buffer = [0; 8192];
        loop {
            let n = file.read(&mut buffer).map_err(io_error)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if file.limit() != 0 {
            return Err(self.changed());
        }
        Ok(Some(Stamp {
            len,
            hash: hash.finalize().into(),
        }))
    }

    pub(super) fn check(&self, expected: Option<Stamp>) -> Result<(), Error> {
        if self.read(expected.map_or(0, |stamp| stamp.len))? != expected {
            return Err(self.changed());
        }
        Ok(())
    }
}

pub(super) fn verify(main: &Path, pos: RegionPos, files: &Files) -> Result<(), Error> {
    for slot in 0..=MAIN {
        Target::new(main, pos, slot).check(files.get(&slot).copied())?;
    }
    Ok(())
}

#[derive(Debug)]
pub(super) struct Snapshot {
    pub files: Files,
    pub records: Vec<Option<Record>>,
}

impl Snapshot {
    pub(super) fn read(main: &Path, region: &mut Region, limits: Limits) -> Result<Self, Error> {
        region.audit_sidecars()?;
        let target = Target::new(main, region.pos(), MAIN);
        let stamp = target
            .read(MAX_REGION_BYTES)?
            .ok_or_else(|| target.changed())?;
        let mut files = Files::from([(MAIN, stamp)]);
        let mut records = vec![None; usize::from(SLOTS)];
        for slot in 0..SLOTS {
            let pos = region.pos().chunk(slot);
            let Some(entry) = region.entry(pos)? else {
                continue;
            };
            if entry.stored_len > i32::MAX as u64 {
                return Err(Error::new(main, Some(pos), ErrorKind::InvalidLength));
            }
            let payload = region
                .read_raw(pos, limits)?
                .ok_or_else(|| Error::new(main, Some(pos), ErrorKind::Changed))?;
            let mut record = Record::replacement(entry.timestamp, entry.compression, &payload);
            record.external = entry.external;
            if entry.external {
                files.insert(slot, record.payload);
            }
            // Validate even a record the caller intends to delete. Corrupt
            // inputs must not silently become free sectors.
            entry
                .compression
                .decode(payload, limits.max_decoded)
                .map_err(|kind| Error::new(main, Some(pos), kind))?;
            records[usize::from(slot)] = Some(record);
        }
        Ok(Self { files, records })
    }
}
