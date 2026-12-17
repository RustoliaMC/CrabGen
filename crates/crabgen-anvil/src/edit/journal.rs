//! A bounded, checksummed ledger of both file sets, tied to one region.
use super::identity::{Files, MAIN, MAX_REGION_BYTES, Stamp};
use crate::{Error, ErrorKind, HEADER, RegionPos, SECTOR, fsops::mutate};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

const MAGIC: &[u8; 8] = b"CGANVL01";
const STAMP_BYTES: usize = 2 + 8 + 32;
const FIXED: usize = MAGIC.len() + 8 + 2 * 2 + 32;
const MAX_LENGTH: usize = FIXED + 2 * (MAIN as usize + 1) * STAMP_BYTES;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Journal {
    pub old: Files,
    pub new: Files,
}

impl Journal {
    pub(super) fn len(&self) -> usize {
        FIXED + (self.old.len() + self.new.len()) * STAMP_BYTES
    }

    pub(super) fn changed(&self) -> impl Iterator<Item = u16> + '_ {
        (0..=MAIN).filter(|slot| self.old.get(slot) != self.new.get(slot))
    }

    fn encode(&self, pos: RegionPos) -> Option<Vec<u8>> {
        let mut bytes = Vec::with_capacity(self.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&pos.x().to_be_bytes());
        bytes.extend_from_slice(&pos.z().to_be_bytes());
        for files in [&self.old, &self.new] {
            bytes.extend_from_slice(&u16::try_from(files.len()).ok()?.to_be_bytes());
            for (id, entry) in files {
                bytes.extend_from_slice(&id.to_be_bytes());
                bytes.extend_from_slice(&entry.len.to_be_bytes());
                bytes.extend_from_slice(&entry.hash);
            }
        }
        let hash = Sha256::digest(&bytes);
        bytes.extend_from_slice(&hash);
        Some(bytes)
    }

    fn decode(pos: RegionPos, bytes: &[u8]) -> Option<Self> {
        let (mut input, hash) = bytes.split_last_chunk::<32>()?;
        if Sha256::digest(input).as_slice() != hash
            || take::<8>(&mut input)? != *MAGIC
            || i32::from_be_bytes(take(&mut input)?) != pos.x()
            || i32::from_be_bytes(take(&mut input)?) != pos.z()
        {
            return None;
        }
        let journal = Self {
            old: read_files(&mut input)?,
            new: read_files(&mut input)?,
        };
        input.is_empty().then_some(journal)
    }

    pub(super) fn write(&self, path: &Path, pos: RegionPos) -> Result<(), Error> {
        let bytes = self.encode(pos).ok_or_else(|| invalid(path))?;
        let mut out = mutate(path, None, || File::create_new(path))?;
        mutate(path, None, || out.write_all(&bytes))?;
        mutate(path, None, || out.flush())?;
        mutate(path, None, || out.sync_all())?;
        drop(out);
        if Self::read(path, pos)? != *self {
            return Err(invalid(path));
        }
        Ok(())
    }

    pub(super) fn read(path: &Path, pos: RegionPos) -> Result<Self, Error> {
        let error = |e| Error::io(path, None, e);
        let meta = fs::symlink_metadata(path).map_err(error)?;
        if !meta.is_file() || meta.len() > MAX_LENGTH as u64 {
            return Err(invalid(path));
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_LENGTH as u64 + 1).read_to_end(&mut bytes))
            .map_err(error)?;
        Self::decode(pos, &bytes).ok_or_else(|| invalid(path))
    }
}

fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (array, rest) = input.split_first_chunk::<N>()?;
    *input = rest;
    Some(*array)
}

fn read_files(input: &mut &[u8]) -> Option<Files> {
    let count = u16::from_be_bytes(take(input)?);
    if !(1..=MAIN + 1).contains(&count) {
        return None;
    }
    let mut files = Files::new();
    for _ in 0..count {
        let slot = u16::from_be_bytes(take(input)?);
        let len = u64::from_be_bytes(take(input)?);
        let hash = take(input)?;
        if slot > MAIN || len == 0 || files.last_key_value().is_some_and(|(&id, _)| id >= slot) {
            return None;
        }
        if slot == MAIN {
            if !(HEADER as u64..=MAX_REGION_BYTES).contains(&len)
                || !len.is_multiple_of(u64::from(SECTOR))
            {
                return None;
            }
        } else if len > i32::MAX as u64 {
            return None;
        }
        files.insert(slot, Stamp { len, hash });
    }
    files.contains_key(&MAIN).then_some(files)
}

pub(super) fn invalid(path: &Path) -> Error {
    Error::new(path, None, ErrorKind::InvalidJournal)
}
