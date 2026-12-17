//! Creation of a compact region and any required sidecars in a fresh directory.

use crate::{
    ChunkPos, Compression, EXTERNAL, Error, ErrorKind, HEADER, RegionPos, SECTOR,
    reader::require_absent,
};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Fresh region builder. Each position can be written once. Records are packed
/// in submission order. Use a private staging directory and publish the whole
/// set only after [`Self::finish`] succeeds. Failure may leave partial files.
#[derive(Debug)]
#[must_use = "a region needs finish() before use"]
pub struct RegionWriter {
    path: PathBuf,
    pos: RegionPos,
    file: File,
    header: [u8; HEADER],
    next: u32,
    failed: bool,
}

impl RegionWriter {
    /// Create a new file at an unused canonical region path. No directory is created.
    ///
    /// # Errors
    ///
    /// Returns errors for invalid names, existing files and I/O failures.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let pos = RegionPos::parse(path)?;
        let mut file = File::create_new(path).map_err(|err| Error::io(path, None, err))?;
        // A dropped writer could leave a sector-aligned file with an all-zero
        // header. Mark its first location invalid until finish writes the table.
        file.write_all(&[0, 0, 0, 1])
            .map_err(|err| Error::io(path, None, err))?;
        Ok(Self {
            path: path.to_owned(),
            pos,
            file,
            header: [0; HEADER],
            next: 2,
            failed: false,
        })
    }

    /// Compress one payload and append it with an explicit timestamp in Unix seconds.
    ///
    /// # Errors
    ///
    /// Returns compression errors or the same failures as [`Self::write_raw`].
    /// Any failed write makes the writer unusable.
    pub fn write(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        compression: Compression,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.append(pos, timestamp, compression, bytes, false)
    }

    /// Append previously encoded bytes verbatim with a timestamp in Unix seconds.
    /// The caller supplies a valid stream matching `compression`. This path
    /// intentionally avoids inflating or checking the compressed stream.
    ///
    /// # Errors
    ///
    /// Fails on duplicate positions, wrong coordinates, empty or oversized payloads,
    /// conflicting sidecars, prior failed writes and I/O errors.
    pub fn write_raw(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        compression: Compression,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.append(pos, timestamp, compression, bytes, true)
    }

    fn append(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        compression: Compression,
        bytes: &[u8],
        encoded: bool,
    ) -> Result<(), Error> {
        let error = |kind| Error::new(&self.path, Some(pos), kind);
        if self.failed {
            return Err(error(ErrorKind::FailedWrite));
        }
        self.failed = true;
        if pos.region() != self.pos {
            return Err(error(ErrorKind::WrongRegion));
        }
        let index = pos.slot() * 4;
        if self.header[index + 3] != 0 {
            return Err(error(ErrorKind::Duplicate));
        }
        if bytes.is_empty() || bytes.len() > i32::MAX as usize {
            return Err(error(ErrorKind::InvalidLength));
        }
        let data;
        let payload = if encoded || compression == Compression::None {
            bytes
        } else {
            data = compression.encode(bytes).map_err(error)?;
            &data
        };
        let size = u32::try_from(payload.len()).map_err(|_| error(ErrorKind::InvalidLength))?;
        let span = size
            .checked_add(5)
            .ok_or_else(|| error(ErrorKind::InvalidLength))?
            .div_ceil(SECTOR);
        let sidecar = pos.sidecar(&self.path);
        let (count, length, codec, inline) = if let Ok(count) = u8::try_from(span) {
            require_absent(&sidecar, pos)?;
            (count, size + 1, compression as u8, payload)
        } else {
            write_sidecar(&sidecar, pos, payload)?;
            (1, 1, compression as u8 | EXTERNAL, &[][..])
        };
        self.file
            .seek(SeekFrom::Start(u64::from(self.next) * u64::from(SECTOR)))
            .and_then(|_| self.file.write_all(&length.to_be_bytes()))
            .and_then(|()| self.file.write_all(&[codec]))
            .and_then(|()| self.file.write_all(inline))
            .map_err(|err| Error::io(&self.path, Some(pos), err))?;
        // At most 1,024 slots of 255 sectors each fit easily in a 24-bit offset.
        let location = (self.next << 8) | u32::from(count);
        self.header[index..index + 4].copy_from_slice(&location.to_be_bytes());
        let stamp = index + HEADER / 2;
        self.header[stamp..stamp + 4].copy_from_slice(&timestamp.to_be_bytes());
        self.next += u32::from(count);
        self.failed = false;
        Ok(())
    }

    /// Finalize padding and header, flush and sync the region file. Sidecars are
    /// synced when written. The caller owns directory durability and publication.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::FailedWrite`] after any failed write or an I/O error
    /// if the region cannot be finalized and synced.
    pub fn finish(mut self) -> Result<(), Error> {
        if self.failed {
            return Err(Error::new(&self.path, None, ErrorKind::FailedWrite));
        }
        self.file
            .set_len(u64::from(self.next) * u64::from(SECTOR))
            .and_then(|()| self.file.rewind())
            .and_then(|()| self.file.write_all(&self.header))
            .and_then(|()| self.file.flush())
            .and_then(|()| self.file.sync_all())
            .map_err(|err| Error::io(&self.path, None, err))
    }
}

fn write_sidecar(path: &Path, pos: ChunkPos, bytes: &[u8]) -> Result<(), Error> {
    let mut file = File::create_new(path).map_err(|err| Error::io(path, Some(pos), err))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|err| Error::io(path, Some(pos), err))
}
