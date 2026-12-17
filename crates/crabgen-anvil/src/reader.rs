//! Read-only validation and payload access.

use crate::{
    ChunkPos, Compression, EXTERNAL, Error, ErrorKind, HEADER, Limits, RegionPos, SECTOR, SLOTS,
};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Metadata of one occupied slot. Lengths exclude record headers and padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Absolute chunk coordinate.
    pub pos: ChunkPos,
    /// Raw timestamp field (normally Unix seconds).
    pub timestamp: u32,
    /// First allocated sector, counted from the start of the region file.
    pub offset: u32,
    /// Number of allocated sectors in the region, including any external stub.
    pub sectors: u8,
    /// Compression of the stored payload.
    pub compression: Compression,
    /// Whether the bytes live in a separate `.mcc` file.
    pub external: bool,
    /// Payload byte length on disk.
    pub stored_len: u64,
}

/// Read-only Anvil region with validated allocations and record headers.
#[derive(Debug)]
pub struct Region {
    path: PathBuf,
    file: File,
    pos: RegionPos,
    slots: Vec<Option<Entry>>,
    free_sectors: u64,
    // Empty locations can retain nonzero timestamps after a stock clear.
    vacant: Vec<(usize, u32)>,
}

impl Region {
    /// Open an existing region, validating locations and record headers without inflating
    /// payloads. External stubs require regular, nonempty sidecars.
    ///
    /// # Errors
    ///
    /// Fails on I/O errors, invalid names or allocations, unsupported compression or
    /// malformed record headers. Inputs must stay unchanged while in use.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let pos = RegionPos::parse(path)?;
        let length = regular_file_len(path, None)?;
        if length < HEADER as u64 || !length.is_multiple_of(u64::from(SECTOR)) {
            return Err(Error::new(path, None, ErrorKind::InvalidSize));
        }
        let mut file = File::open(path).map_err(|err| Error::io(path, None, err))?;
        let mut header = [0; HEADER];
        file.read_exact(&mut header)
            .map_err(|err| Error::io(path, None, err))?;
        let sectors = length / u64::from(SECTOR);
        let mut locations = allocations(path, pos, &header, sectors)?;
        // Read headers in on-disk order. Overlapping locations must fail even if
        // their individual record lengths look plausible.
        locations.sort_unstable_by_key(|location| location.offset);
        let mut slots = vec![None; usize::from(SLOTS)];
        let mut free_sectors = sectors - 2;
        let mut previous: Option<Location> = None;
        for location in locations {
            let chunk = location.pos;
            if let Some(other) = previous
                && other.end() > location.offset
            {
                return Err(Error::new(path, Some(chunk), ErrorKind::Overlap(other.pos)));
            }
            previous = Some(location);
            free_sectors -= u64::from(location.sectors);
            slots[chunk.slot()] = Some(entry(path, &mut file, location)?);
        }
        let vacant = header[HEADER / 2..]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, &raw)| {
                let stamp = u32::from_be_bytes(raw);
                (slots[index].is_none() && stamp != 0).then_some((index, stamp))
            })
            .collect();
        Ok(Self {
            path: path.to_owned(),
            file,
            pos,
            slots,
            free_sectors,
            vacant,
        })
    }

    /// Region coordinates parsed from the path.
    #[must_use]
    pub fn pos(&self) -> RegionPos {
        self.pos
    }

    /// Number of complete unallocated sectors in this file.
    #[must_use]
    pub fn free_sectors(&self) -> u64 {
        self.free_sectors
    }

    /// Iterate occupied slots in slot order without reading payloads.
    pub fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        self.slots.iter().flatten().copied()
    }

    /// Look up record metadata, returning `None` for an empty slot.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::WrongRegion`] if the chunk belongs to another region.
    pub fn entry(&self, pos: ChunkPos) -> Result<Option<Entry>, Error> {
        if pos.region() != self.pos {
            return Err(Error::new(&self.path, Some(pos), ErrorKind::WrongRegion));
        }
        Ok(self.slots[pos.slot()])
    }

    /// Return the original timestamp, including a retained value in an empty slot.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::WrongRegion`] for a chunk outside this region.
    pub fn timestamp(&self, pos: ChunkPos) -> Result<u32, Error> {
        if let Some(entry) = self.entry(pos)? {
            return Ok(entry.timestamp);
        }
        Ok(self
            .vacant
            .binary_search_by_key(&pos.slot(), |&(slot, _)| slot)
            .map_or(0, |index| self.vacant[index].1))
    }

    /// Read stored bytes without decompression or stream validation.
    /// Only `limits.max_stored` applies. An absent slot returns `None`.
    ///
    /// # Errors
    ///
    /// Fails for wrong coordinates, size limits, I/O errors or a changed sidecar length.
    pub fn read_raw(&mut self, pos: ChunkPos, limits: Limits) -> Result<Option<Vec<u8>>, Error> {
        self.entry(pos)?
            .map(|entry| self.payload(entry, limits))
            .transpose()
    }

    /// Read a single uncompressed payload. An absent slot returns `None`.
    ///
    /// # Errors
    ///
    /// Returns errors from [`Self::read_raw`], invalid compressed streams and
    /// [`ErrorKind::DecodedLimit`] when inflation exceeds the caller's byte limit.
    pub fn read(&mut self, pos: ChunkPos, limits: Limits) -> Result<Option<Vec<u8>>, Error> {
        let Some(entry) = self.entry(pos)? else {
            return Ok(None);
        };
        let bytes = self.payload(entry, limits)?;
        entry
            .compression
            .decode(bytes, limits.max_decoded)
            .map(Some)
            .map_err(|kind| Error::new(&self.path, Some(pos), kind))
    }

    fn payload(&mut self, entry: Entry, limits: Limits) -> Result<Vec<u8>, Error> {
        let pos = Some(entry.pos);
        let limit = || Error::new(&self.path, pos, ErrorKind::StoredLimit);
        let len = usize::try_from(entry.stored_len).map_err(|_| limit())?;
        if len > limits.max_stored {
            return Err(limit());
        }
        let mut data = Vec::new();
        data.try_reserve_exact(len)
            .map_err(|_| Error::new(&self.path, pos, ErrorKind::Allocation))?;
        data.resize(len, 0);
        if entry.external {
            let path = entry.pos.sidecar(&self.path);
            if regular_file_len(&path, pos)? != entry.stored_len {
                return Err(Error::new(&path, pos, ErrorKind::InvalidLength));
            }
            File::open(&path)
                .and_then(|mut file| file.read_exact(&mut data))
                .map_err(|err| Error::io(&path, pos, err))?;
        } else {
            self.file
                .seek(SeekFrom::Start(byte_offset(entry.offset) + 5))
                .and_then(|_| self.file.read_exact(&mut data))
                .map_err(|err| Error::io(&self.path, pos, err))?;
        }
        Ok(data)
    }

    /// Check for orphaned canonical `.mcc` files in this region.
    ///
    /// This optional audit may perform one metadata lookup per slot. It never
    /// removes sidecars or inspects other regions.
    ///
    /// # Errors
    ///
    /// Fails on the first orphan, missing external payload or filesystem error.
    pub fn audit_sidecars(&self) -> Result<(), Error> {
        for slot in 0..SLOTS {
            let pos = self.pos.chunk(slot);
            let path = pos.sidecar(&self.path);
            if self.slots[usize::from(slot)].is_some_and(|entry| entry.external) {
                regular_file_len(&path, Some(pos))?;
            } else {
                require_absent(&path, pos)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn require_absent(path: &Path, pos: ChunkPos) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(Error::new(path, Some(pos), ErrorKind::StaleSidecar)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(Error::io(path, Some(pos), err)),
    }
}

fn regular_file_len(path: &Path, pos: Option<ChunkPos>) -> Result<u64, Error> {
    let metadata = fs::symlink_metadata(path).map_err(|err| Error::io(path, pos, err))?;
    if !metadata.is_file() {
        return Err(Error::new(path, pos, ErrorKind::InvalidFile));
    }
    Ok(metadata.len())
}

fn byte_offset(sector: u32) -> u64 {
    u64::from(sector) * u64::from(SECTOR)
}

#[derive(Debug, Clone, Copy)]
struct Location {
    pos: ChunkPos,
    timestamp: u32,
    offset: u32,
    sectors: u8,
}

impl Location {
    fn end(self) -> u32 {
        // The offset is 24 bits, and the sector count is 8 bits.
        self.offset + u32::from(self.sectors)
    }
}

fn allocations(
    path: &Path,
    region: RegionPos,
    header: &[u8; HEADER],
    total: u64,
) -> Result<Vec<Location>, Error> {
    let mut locations = Vec::new();
    let (offsets, timestamps) = header.split_at(HEADER / 2);
    for ((slot, [a, b, c, sectors]), timestamp) in (0..SLOTS)
        .zip(offsets.as_chunks::<4>().0)
        .zip(timestamps.as_chunks::<4>().0)
    {
        let offset = u32::from_be_bytes([0, *a, *b, *c]);
        if offset == 0 && *sectors == 0 {
            continue;
        }
        let location = Location {
            pos: region.chunk(slot),
            offset,
            sectors: *sectors,
            timestamp: u32::from_be_bytes(*timestamp),
        };
        if offset < 2 || *sectors == 0 || u64::from(location.end()) > total {
            return Err(Error::new(
                path,
                Some(location.pos),
                ErrorKind::InvalidLocation,
            ));
        }
        locations.push(location);
    }
    Ok(locations)
}

fn entry(path: &Path, file: &mut File, location: Location) -> Result<Entry, Error> {
    let Location {
        pos,
        timestamp,
        offset,
        sectors,
    } = location;
    let error = |kind| Error::new(path, Some(pos), kind);
    let mut header = [0; 5];
    file.seek(SeekFrom::Start(byte_offset(offset)))
        .and_then(|_| file.read_exact(&mut header))
        .map_err(|err| error(ErrorKind::Io(err)))?;
    let [a, b, c, d, code] = header;
    let length = u32::from_be_bytes([a, b, c, d]);
    let external = code & EXTERNAL != 0;
    if length == 0 || length > u32::from(sectors) * SECTOR - 4 || external != (length == 1) {
        return Err(error(ErrorKind::InvalidLength));
    }
    let compression = Compression::try_from(code & !EXTERNAL).map_err(error)?;
    let stored_len = if external {
        let sidecar = pos.sidecar(path);
        let size = regular_file_len(&sidecar, Some(pos))?;
        if size == 0 {
            return Err(Error::new(&sidecar, Some(pos), ErrorKind::InvalidLength));
        }
        size
    } else {
        u64::from(length - 1)
    };
    Ok(Entry {
        pos,
        timestamp,
        offset,
        sectors,
        compression,
        external,
        stored_len,
    })
}
