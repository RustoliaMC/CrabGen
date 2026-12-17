//! Build a fresh output tree one region at a time. Directory names are
//! internal. Only the exact, sealed relative path inventory may be installed.

use super::{
    Cancellation, Digest, Dimension, Disk, Error, Hash, Index, MAX_SIDECARS, STORES, Sha256, at,
    check,
    disk::{self, feed_id},
    session,
    stream::{self, Head, Header, Link},
};
use crabgen_anvil::{Compression, Limits, Region, RegionPos, RegionWriter};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

/// Verified, private Anvil artifacts. No metadata or publication is included.
/// Recheck [`Self::verify`] immediately before installation. Link only the
/// listed files, external payloads before region headers, into a separately
/// reserved new destination. Never recursively copy or remove the stage.
#[derive(Debug)]
pub struct Output {
    /// Absolute path of the unique fresh output directory.
    pub root: PathBuf,
    /// All occupied store files, relative to the root.
    pub regions: Vec<PathBuf>,
    /// All external payloads, relative to the root.
    pub sidecars: Vec<PathBuf>,
    dimension: Dimension,
    layout: Hash,
    seal: Hash,
}

impl Output {
    fn create(parent: &Path, dimension: Dimension) -> Result<Self, Error> {
        let root = disk::unique(parent, "packed")?;
        let output = Self {
            root,
            dimension,
            regions: Vec::new(),
            sidecars: Vec::new(),
            layout: [0; 32],
            seal: [0; 32],
        };
        for path in output.directories() {
            fs::create_dir(&path).map_err(at(&path))?;
            session::check_file(&path, true)?;
        }
        disk::sync(parent)?;
        Ok(output)
    }

    fn directories(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.root.clone()];
        let mut parent = self.root.clone();
        for part in self.dimension.directory().split('/') {
            parent.push(part);
            paths.push(parent.clone());
        }
        paths.extend(STORES.map(|store| parent.join(store.directory())));
        paths
    }

    fn paths(&self, region: RegionPos) -> [PathBuf; 3] {
        let prefix = Path::new(self.dimension.directory());
        STORES.map(|store| prefix.join(store.directory()).join(region.file_name()))
    }

    fn layout_hash(&self) -> Hash {
        let mut hash = Sha256::new();
        let mut feed =
            |path: &Path| stream::feed(&mut hash, Some(path.as_os_str().as_encoded_bytes()));
        feed(&self.root);
        for path in &self.sidecars {
            feed(path);
        }
        feed(Path::new(""));
        for path in &self.regions {
            feed(path);
        }
        hash.finalize().into()
    }

    fn fingerprint(&self, stop: &Cancellation) -> Result<Hash, Error> {
        check(stop)?;
        // The manifest is caller-readable. Check its digest before resolving
        // any submitted relative path, including the root.
        if self.layout_hash() != self.layout {
            return Err(Error::Changed(self.root.clone()));
        }
        let mut hash = Sha256::new().chain_update(self.layout);
        for path in self.directories() {
            feed_id(&mut hash, session::check_file(&path, true)?);
        }
        let mut buffer = vec![0; 64 * 1024];
        for relative in self.sidecars.iter().chain(&self.regions) {
            check(stop)?;
            let path = self.root.join(relative);
            let id = session::check_file(&path, false)?;
            feed_id(&mut hash, id);
            let mut file = File::open(&path).map_err(at(&path))?;
            let length = file.metadata().map_err(at(&path))?.len();
            hash.update(length.to_be_bytes());
            loop {
                check(stop)?;
                let n = file.read(&mut buffer).map_err(at(&path))?;
                if n == 0 {
                    break;
                }
                hash.update(&buffer[..n]);
            }
            if session::check_file(&path, false)? != id {
                return Err(Error::Changed(path));
            }
        }
        Ok(hash.finalize().into())
    }

    /// Recheck the original private paths, identities, single-link ownership
    /// and exact bytes of all listed files. Unlisted names are never installed.
    ///
    /// # Errors
    /// Fails for a modified path list, changed file or directory, missing
    /// file, unexpected link, cancellation or I/O error.
    pub fn verify(&self, stop: &Cancellation) -> Result<(), Error> {
        if self.fingerprint(stop)? != self.seal {
            return Err(Error::Changed(self.root.clone()));
        }
        Ok(())
    }

    fn describe(&mut self, relative: &Path, file: &Region) -> Result<(), Error> {
        for entry in file.entries() {
            if entry.timestamp != 0 || entry.compression != Compression::Zlib {
                return Err(Error::Changed(self.root.join(relative)));
            }
            if entry.external {
                if self.sidecars.len() >= MAX_SIDECARS {
                    return Err(Error::Limit("sidecars"));
                }
                let pos = entry.pos;
                let path = relative.with_file_name(format!("c.{}.{}.mcc", pos.x, pos.z));
                self.sidecars.push(path);
            }
        }
        self.regions.push(relative.to_owned());
        Ok(())
    }
}

type Slots = Vec<(Link, Header)>;

fn slots(
    disk: &mut Disk,
    region: RegionPos,
    head: &Head,
    stop: &Cancellation,
) -> Result<Slots, Error> {
    let mut link = head.last;
    let mut rows = head.rows;
    let count = rows.iter().map(|r| r.count_ones() as usize).sum();
    let mut slots = Vec::with_capacity(count);
    let mut limit = disk.stream.metadata().map_err(at(&disk.path))?.len();
    for _ in 0..count {
        check(stop)?;
        disk.seek(link.offset)?;
        let header = Header::read(disk, link.offset, limit)?;
        let slot = header.pos.slot();
        let bit = 1 << (slot % 32);
        if header.pos.region() != region || rows[slot / 32] & bit == 0 {
            return Err(Error::Changed(disk.path.clone()));
        }
        rows[slot / 32] &= !bit;
        limit = link.offset;
        let previous = header.previous;
        slots.push((link, header));
        link = previous;
    }
    if link != Link::default() {
        return Err(Error::Changed(disk.path.clone()));
    }
    slots.sort_unstable_by_key(|(_, header)| header.pos.slot());
    Ok(slots)
}

fn group(
    disk: &mut Disk,
    output: &mut Output,
    region: RegionPos,
    head: &Head,
    stop: &Cancellation,
) -> Result<(), Error> {
    let slots = slots(disk, region, head, stop)?;
    let paths = output.paths(region);
    let mut writers: [Option<RegionWriter>; 3] = Default::default();
    for (link, header) in &slots {
        check(stop)?;
        header.copy(disk, *link, |index, payload| {
            let target = &mut writers[index];
            let writer = match target {
                Some(writer) => writer,
                None => target.insert(RegionWriter::create(output.root.join(&paths[index]))?),
            };
            writer.write_raw(header.pos, 0, Compression::Zlib, payload)?;
            Ok(())
        })?;
    }
    let mut files: [Option<Region>; 3] = Default::default();
    for (index, writer) in writers.into_iter().enumerate() {
        if let Some(writer) = writer {
            check(stop)?;
            #[cfg(test)]
            super::tests::boundary(&output.root)?;
            writer.finish()?;
            let file = Region::open(output.root.join(&paths[index]))?;
            output.describe(&paths[index], &file)?;
            files[index] = Some(file);
        }
    }
    compare(&mut files, &slots, stop)
}

fn compare(
    files: &mut [Option<Region>; 3],
    slots: &Slots,
    stop: &Cancellation,
) -> Result<(), Error> {
    let mut totals = [0; 3];
    for (_, header) in slots {
        check(stop)?;
        let mut hash = stream::raw_hash(header.pos);
        for (index, file) in files.iter_mut().enumerate() {
            let bytes = match file {
                Some(file) => file.read(header.pos, Limits::default())?,
                None => None,
            };
            totals[index] += usize::from(bytes.is_some());
            stream::feed(&mut hash, bytes.as_deref());
        }
        let digest: Hash = hash.finalize().into();
        if digest != header.raw {
            return Err(Error::Invalid(header.pos));
        }
    }
    for (file, count) in files.iter().zip(totals) {
        if file
            .as_ref()
            .is_some_and(|region| region.entries().count() != count)
        {
            return Err(Error::Coverage);
        }
    }
    Ok(())
}

pub(super) fn pack(
    disk: &mut Disk,
    dimension: Dimension,
    index: &Index,
    stop: &Cancellation,
) -> Result<Output, Error> {
    let mut output = Output::create(&disk.path, dimension)?;
    for (&[x, z], head) in index {
        check(stop)?;
        let region = RegionPos::new(x, z).ok_or(Error::Coverage)?;
        group(disk, &mut output, region, head, stop)?;
    }
    for path in output.directories().iter().rev() {
        disk::sync(path)?;
    }
    output.layout = output.layout_hash();
    output.seal = output.fingerprint(stop)?;
    Ok(output)
}
