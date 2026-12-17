//! A physical hash chain in insertion order and one reverse chain per region.
//! Each 92-byte header links to the preceding frame for this region, allowing
//! one region's slot index to be reconstructed without sorting the whole job.

use super::{
    Cancellation, ChunkPos, Digest, Dimension, Disk, Error, Hash, MAX_REGIONS, Record, RegionPos,
    STORES, Sha256, at, check, disk, session,
};
use crabgen_anvil::Limits;
use flate2::{Compression, write::ZlibEncoder};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
};

const HEADER: usize = 92;
pub(super) type Index = BTreeMap<[i32; 2], Head>;

pub(super) fn key(region: RegionPos) -> [i32; 2] {
    [region.x(), region.z()]
}

pub(super) fn position(record: &Record) -> ChunkPos {
    let [x, z] = record.position;
    ChunkPos::new(x, z)
}

fn payloads(record: &Record) -> [Option<&[u8]>; 3] {
    [
        Some(&record.terrain),
        record.entities.as_deref(),
        record.points.as_deref(),
    ]
}

fn in_bounds(pos: ChunkPos) -> bool {
    [pos.x, pos.z]
        .into_iter()
        .all(|n| (-crate::WORLD_LIMIT..crate::WORLD_LIMIT).contains(&(i64::from(n) * 16)))
}

pub(super) fn validate(record: &Record, dimension: Dimension, path: &Path) -> Result<(), Error> {
    let pos = position(record);
    if !in_bounds(pos) {
        return Err(Error::Invalid(pos));
    }
    for (store, bytes) in STORES.into_iter().zip(payloads(record)) {
        let Some(bytes) = bytes else {
            continue;
        };
        let (status, _) = session::record_info(bytes, path, pos, store, dimension, true)?;
        match status {
            session::Status::Full => {}
            session::Status::Partial(stage)
                if matches!(
                    stage.as_str(),
                    "minecraft:structure_starts"
                        | "minecraft:noise_biomes"
                        | "minecraft:terrain"
                        | "minecraft:initialize_light"
                ) => {}
            session::Status::Partial(_) | session::Status::Absent => {
                return Err(Error::Invalid(pos));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Link {
    pub(super) offset: u64,
    pub(super) digest: Hash,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Head {
    pub(super) rows: [u32; 32],
    pub(super) last: Link,
}

impl Head {
    pub(super) fn mark(&mut self, pos: ChunkPos) -> Result<(), Error> {
        let slot = pos.slot();
        let bit = 1 << (slot % 32);
        let row = &mut self.rows[slot / 32];
        if *row & bit != 0 {
            return Err(Error::Duplicate(pos));
        }
        *row |= bit;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Progress {
    pub(super) count: u64,
    pub(super) end: u64,
    pub(super) prefix: Hash,
    pub(super) chain: Hash,
}

fn combine(previous: Hash, digest: Hash) -> Hash {
    Sha256::new()
        .chain_update(previous)
        .chain_update(digest)
        .finalize()
        .into()
}

impl Progress {
    pub(super) fn new(dimension: Dimension, input: Hash) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"CrabGen fresh spool v1\0");
        hash.update(dimension.directory().as_bytes());
        hash.update(input);
        let prefix = hash.finalize().into();
        Self {
            count: 0,
            end: 0,
            prefix,
            chain: prefix,
        }
    }

    fn advance(&mut self, head: &mut Head, header: &Header, digest: Hash) -> Result<(), Error> {
        head.last = Link {
            offset: self.end,
            digest,
        };
        self.end = header.end(self.end)?;
        self.count = self.count.checked_add(1).ok_or(Error::Limit("count"))?;
        self.prefix = combine(self.prefix, header.raw);
        self.chain = combine(self.chain, digest);
        Ok(())
    }
}

/// Recompute a spool prefix from regenerated records in constant space.
/// No compression, filesystem access, NBT validation or coverage tracking.
/// Compare both `len()` and `digest()` before accepting regenerated state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefix {
    count: u64,
    digest: Hash,
}

impl Prefix {
    /// Begin deterministic replay with the job fingerprint used at creation.
    #[must_use]
    pub fn new(dimension: Dimension, input: Hash) -> Self {
        Self {
            count: 0,
            digest: Progress::new(dimension, input).prefix,
        }
    }

    /// Include records in the same order as the original appends. Splitting
    /// this slice into multiple calls does not change the digest.
    ///
    /// # Errors
    /// Rejects a prefix longer than the spool's maximum slot count.
    pub fn extend(&mut self, records: &[Record]) -> Result<(), Error> {
        let count = self
            .count
            .checked_add(records.len() as u64)
            .filter(|&n| n <= MAX_REGIONS as u64 * 1024)
            .ok_or(Error::Limit("count"))?;
        for record in records {
            self.digest = combine(self.digest, raw_digest(record));
        }
        self.count = count;
        Ok(())
    }

    /// Number of records replayed so far.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.count
    }

    /// Whether replay is at the start of the stream.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Current pin for comparison with [`super::Spool::prefix`].
    #[must_use]
    pub fn digest(&self) -> Hash {
        self.digest
    }
}

fn raw_digest(record: &Record) -> Hash {
    let mut hash = raw_hash(position(record));
    for bytes in payloads(record) {
        feed(&mut hash, bytes);
    }
    hash.finalize().into()
}

/// Hash only the exact materialized record. Each store is length-prefixed.
/// A sentinel length distinguishes an absent store from malformed empty input.
pub(super) fn raw_hash(pos: ChunkPos) -> Sha256 {
    Sha256::new()
        .chain_update(pos.x.to_be_bytes())
        .chain_update(pos.z.to_be_bytes())
}

pub(super) fn feed(hash: &mut Sha256, bytes: Option<&[u8]>) {
    if let Some(payload) = bytes {
        hash.update((payload.len() as u64).to_be_bytes());
        hash.update(payload);
    } else {
        hash.update(u64::MAX.to_be_bytes());
    }
}

#[derive(Debug)]
pub(super) struct Header {
    pub(super) pos: ChunkPos,
    pub(super) previous: Link,
    pub(super) raw: Hash,
    lengths: [u32; 3],
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    let (first, tail) = bytes.split_first_chunk()?;
    *bytes = tail;
    Some(*first)
}

impl Header {
    fn encode(&self) -> [u8; HEADER] {
        let mut bytes = [0; HEADER];
        bytes[..4].copy_from_slice(&self.pos.x.to_be_bytes());
        bytes[4..8].copy_from_slice(&self.pos.z.to_be_bytes());
        bytes[8..16].copy_from_slice(&self.previous.offset.to_be_bytes());
        bytes[16..48].copy_from_slice(&self.previous.digest);
        bytes[48..80].copy_from_slice(&self.raw);
        for (dst, len) in bytes[80..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.lengths)
        {
            dst.copy_from_slice(&len.to_be_bytes());
        }
        bytes
    }

    fn end(&self, offset: u64) -> Result<u64, Error> {
        let stored: u64 = self.lengths.into_iter().map(u64::from).sum();
        offset
            .checked_add(HEADER as u64 + stored)
            .ok_or(Error::Limit("offset"))
    }

    pub(super) fn read(disk: &mut Disk, offset: u64, limit: u64) -> Result<Self, Error> {
        let invalid = || Error::Changed(disk.path.clone());
        if limit.saturating_sub(offset) < HEADER as u64 {
            return Err(invalid());
        }
        let mut bytes = [0; HEADER];
        disk.stream.read_exact(&mut bytes).map_err(at(&disk.path))?;
        let mut rest = &bytes[..];
        let pos = ChunkPos::new(
            i32::from_be_bytes(take(&mut rest).ok_or_else(invalid)?),
            i32::from_be_bytes(take(&mut rest).ok_or_else(invalid)?),
        );
        let previous = Link {
            offset: u64::from_be_bytes(take(&mut rest).ok_or_else(invalid)?),
            digest: take(&mut rest).ok_or_else(invalid)?,
        };
        let raw = take(&mut rest).ok_or_else(invalid)?;
        let mut lengths = [0; 3];
        for len in &mut lengths {
            *len = u32::from_be_bytes(take(&mut rest).ok_or_else(invalid)?);
            if *len as usize > Limits::default().max_stored {
                return Err(invalid());
            }
        }
        let header = Self {
            pos,
            previous,
            raw,
            lengths,
        };
        if !in_bounds(pos) || lengths[0] == 0 || header.end(offset)? > limit {
            return Err(invalid());
        }
        Ok(header)
    }

    fn read_payloads(
        &self,
        disk: &mut Disk,
        mut visit: impl FnMut(usize, &[u8]) -> Result<(), Error>,
    ) -> Result<Hash, Error> {
        let mut hash = Sha256::new().chain_update(self.encode());
        for (index, len) in self.lengths.into_iter().enumerate() {
            if len == 0 {
                continue;
            }
            let mut bytes = vec![0; len as usize];
            disk.stream.read_exact(&mut bytes).map_err(at(&disk.path))?;
            hash.update(&bytes);
            visit(index, &bytes)?;
        }
        Ok(hash.finalize().into())
    }

    pub(super) fn copy(
        &self,
        disk: &mut Disk,
        link: Link,
        write: impl FnMut(usize, &[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        disk.seek(
            link.offset
                .checked_add(HEADER as u64)
                .ok_or(Error::Limit("offset"))?,
        )?;
        if self.read_payloads(disk, write)? != link.digest {
            return Err(Error::Changed(disk.path.clone()));
        }
        Ok(())
    }
}

pub(super) fn append(
    disk: &mut Disk,
    head: &mut Head,
    progress: &mut Progress,
    record: &Record,
) -> Result<(), Error> {
    let pos = position(record);
    let raw = raw_digest(record);
    let mut data: [Vec<u8>; 3] = Default::default();
    let mut lengths = [0; 3];
    for (index, payload) in payloads(record).into_iter().enumerate() {
        if let Some(payload) = payload {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(payload).map_err(at(&disk.path))?;
            let bytes = encoder.finish().map_err(at(&disk.path))?;
            if bytes.len() > Limits::default().max_stored {
                return Err(Error::Invalid(pos));
            }
            lengths[index] = u32::try_from(bytes.len()).map_err(|_| Error::Invalid(pos))?;
            data[index] = bytes;
        }
    }
    let header = Header {
        pos,
        previous: head.last,
        raw,
        lengths,
    };
    let bytes = header.encode();
    let mut hash = Sha256::new().chain_update(bytes);
    disk::mutate(&disk.path, || disk.stream.write_all(&bytes))?;
    for payload in data {
        if payload.is_empty() {
            continue;
        }
        disk::mutate(&disk.path, || disk.stream.write_all(&payload))?;
        hash.update(payload);
    }
    progress.advance(head, &header, hash.finalize().into())
}

pub(super) fn replay(
    disk: &mut Disk,
    mut progress: Progress,
    expected: Progress,
    stop: &Cancellation,
) -> Result<Index, Error> {
    let mut index = Index::new();
    disk.seek(0)?;
    while progress.end < expected.end {
        check(stop)?;
        let header = Header::read(disk, progress.end, expected.end)?;
        let key = key(header.pos.region());
        if index.len() >= MAX_REGIONS && !index.contains_key(&key) {
            return Err(Error::Limit("distinct regions"));
        }
        let head = index.entry(key).or_default();
        if head.last != header.previous {
            return Err(Error::Changed(disk.path.clone()));
        }
        head.mark(header.pos)?;
        let digest = header.read_payloads(disk, |_, _| Ok(()))?;
        progress.advance(head, &header, digest)?;
    }
    if progress != expected {
        return Err(Error::Changed(disk.path.clone()));
    }
    Ok(index)
}
