//! Exclusive spool ownership and atomic prefix replacement.
//! Only the verified records handle is ever truncated, and only on recovery.
use super::{Digest, Error, Hash, Progress, Sha256, at, session};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const DATA: &str = "records";
const STATE: &str = "checkpoint";
const MAGIC: &[u8; 8] = b"CRSPOOL1";
// Magic, count, end offset, logical prefix, physical chain, owner-bound checksum.
const MARKER: usize = 8 + 8 + 8 + 32 + 32 + 32;

pub(super) fn mutate<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> Result<T, Error> {
    #[cfg(test)]
    super::tests::boundary(path)?;
    op().map_err(at(path))
}

pub(super) fn sync(dir: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        File::open(dir)
            .and_then(|f| f.sync_all())
            .map_err(at(dir))?;
    }
    Ok(())
}

pub(super) fn unique(root: &Path, purpose: &str) -> Result<PathBuf, Error> {
    let nonce = getrandom::u64().map_err(|e| at(root)(io::Error::other(e)))?;
    Ok(root.join(format!("{purpose}-{nonce:016x}")))
}

fn controlled(path: &Path) -> Result<(PathBuf, PathBuf), Error> {
    let reject = || Error::Changed(path.to_owned());
    let name = path.file_name().ok_or_else(reject)?;
    let parent = path.parent().ok_or_else(reject)?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    session::check_file(parent, true)?;
    let stage = fs::canonicalize(parent).map_err(at(parent))?;
    Ok((stage.join(name), stage))
}

fn claim(path: &Path, stream: &File) -> Result<(), Error> {
    stream.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => Error::Busy(path.to_owned()),
        fs::TryLockError::Error(e) => at(path)(e),
    })
}

fn same_handle(path: &Path, stream: &File) -> Result<session::Identity, Error> {
    let (id, links) = session::identify_file(stream).map_err(at(path))?;
    if links != 1 || id != session::check_file(path, false)? {
        return Err(Error::Changed(path.to_owned()));
    }
    Ok(id)
}

pub(super) fn feed_id(hash: &mut Sha256, id: session::Identity) {
    for part in id.parts() {
        hash.update(part.to_be_bytes());
    }
}

fn ownership(path: &Path, stream: &File, initial: Hash) -> Result<Hash, Error> {
    let root = path
        .parent()
        .ok_or_else(|| Error::Changed(path.to_owned()))?;
    let mut hash = Sha256::new();
    hash.update(initial);
    hash.update(path.as_os_str().as_encoded_bytes());
    feed_id(&mut hash, session::check_file(root, true)?);
    feed_id(&mut hash, session::check_file(path, true)?);
    feed_id(&mut hash, same_handle(&path.join(DATA), stream)?);
    Ok(hash.finalize().into())
}

#[derive(Debug)]
pub(super) struct Disk {
    pub(super) path: PathBuf,
    pub(super) stream: File,
    initial: Hash,
    owner: Hash,
    modified: SystemTime,
}

impl Disk {
    fn new(path: PathBuf, stream: File, initial: Progress) -> Result<Self, Error> {
        claim(&path, &stream)?;
        let owner = ownership(&path, &stream, initial.prefix)?;
        let modified = stream
            .metadata()
            .and_then(|m| m.modified())
            .map_err(at(&path))?;
        Ok(Self {
            path,
            stream,
            initial: initial.prefix,
            owner,
            modified,
        })
    }

    pub(super) fn create(path: &Path, initial: Progress) -> Result<Self, Error> {
        let (path, stage) = controlled(path)?;
        fs::create_dir(&path).map_err(at(&path))?;
        session::check_file(&path, true)?;
        let data = path.join(DATA);
        let stream = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&data)
            .map_err(at(&data))?;
        let disk = Self::new(path, stream, initial)?;
        disk.stream.sync_all().map_err(at(&data))?;
        disk.write_marker(&disk.path.join(STATE), initial)?;
        sync(&disk.path)?;
        sync(&stage)?;
        disk.verify(initial)?;
        Ok(disk)
    }

    pub(super) fn open(path: &Path, initial: Progress) -> Result<(Self, Progress), Error> {
        let (path, _) = controlled(path)?;
        session::check_file(&path, true)?;
        let data = path.join(DATA);
        let original = session::check_file(&data, false)?;
        let stream = File::options()
            .read(true)
            .write(true)
            .open(&data)
            .map_err(at(&data))?;
        if same_handle(&data, &stream)? != original {
            return Err(Error::Changed(data));
        }
        let disk = Self::new(path, stream, initial)?;
        let progress = disk.marker(&disk.path.join(STATE))?;
        if disk.stream.metadata().map_err(at(&data))?.len() < progress.end {
            return Err(Error::Changed(data));
        }
        Ok((disk, progress))
    }

    fn checksum(&self, id: session::Identity, data: &[u8]) -> Hash {
        let mut hash = Sha256::new();
        hash.update(self.owner);
        feed_id(&mut hash, id);
        hash.update(data);
        hash.finalize().into()
    }

    fn marker(&self, path: &Path) -> Result<Progress, Error> {
        let invalid = || Error::Changed(path.to_owned());
        let id = session::check_file(path, false)?;
        let mut file = File::open(path).map_err(at(path))?;
        if same_handle(path, &file)? != id
            || file.metadata().map_err(at(path))?.len() != MARKER as u64
        {
            return Err(invalid());
        }
        let mut bytes = [0; MARKER];
        file.read_exact(&mut bytes).map_err(at(path))?;
        let (body, seal) = bytes.split_at(MARKER - 32);
        if !body.starts_with(MAGIC) || self.checksum(id, body) != seal {
            return Err(invalid());
        }
        Ok(Progress {
            count: u64::from_be_bytes(bytes[8..16].try_into().map_err(|_| invalid())?),
            end: u64::from_be_bytes(bytes[16..24].try_into().map_err(|_| invalid())?),
            prefix: bytes[24..56].try_into().map_err(|_| invalid())?,
            chain: bytes[56..88].try_into().map_err(|_| invalid())?,
        })
    }

    fn write_marker(&self, path: &Path, progress: Progress) -> Result<(), Error> {
        let mut file = mutate(path, || File::create_new(path))?;
        let mut bytes = Vec::with_capacity(MARKER);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&progress.count.to_be_bytes());
        bytes.extend_from_slice(&progress.end.to_be_bytes());
        bytes.extend_from_slice(&progress.prefix);
        bytes.extend_from_slice(&progress.chain);
        let checksum = self.checksum(same_handle(path, &file)?, &bytes);
        bytes.extend_from_slice(&checksum);
        mutate(path, || file.write_all(&bytes))?;
        mutate(path, || file.sync_all())?;
        drop(file);
        if self.marker(path)? != progress {
            return Err(Error::Changed(path.to_owned()));
        }
        Ok(())
    }

    fn unchanged(&self, progress: Progress) -> Result<(), Error> {
        if ownership(&self.path, &self.stream, self.initial)? != self.owner
            || self.marker(&self.path.join(STATE))? != progress
        {
            return Err(Error::Changed(self.path.clone()));
        }
        Ok(())
    }

    pub(super) fn verify(&self, progress: Progress) -> Result<(), Error> {
        self.unchanged(progress)?;
        let metadata = self.stream.metadata().map_err(at(&self.path))?;
        if metadata.len() != progress.end
            || metadata.modified().map_err(at(&self.path))? != self.modified
        {
            return Err(Error::Changed(self.path.clone()));
        }
        Ok(())
    }

    pub(super) fn recover(&mut self, progress: Progress) -> Result<(), Error> {
        self.unchanged(progress)?;
        let metadata = self.stream.metadata().map_err(at(&self.path))?;
        if metadata.len() < progress.end
            || metadata.modified().map_err(at(&self.path))? != self.modified
        {
            return Err(Error::Changed(self.path.clone()));
        }
        if metadata.len() > progress.end {
            mutate(&self.path, || self.stream.set_len(progress.end))?;
            self.stream.sync_all().map_err(at(&self.path))?;
            self.refresh()?;
        }
        self.verify(progress)
    }

    pub(super) fn seek(&mut self, offset: u64) -> Result<(), Error> {
        self.stream
            .seek(SeekFrom::Start(offset))
            .map_err(at(&self.path))?;
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), Error> {
        self.modified = self
            .stream
            .metadata()
            .and_then(|m| m.modified())
            .map_err(at(&self.path))?;
        Ok(())
    }

    pub(super) fn commit(&mut self, previous: Progress, next: Progress) -> Result<(), Error> {
        mutate(&self.path, || self.stream.sync_all())?;
        self.refresh()?;
        self.unchanged(previous)?;
        let draft = unique(&self.path, "draft")?;
        self.write_marker(&draft, next)?;
        self.unchanged(previous)?;
        if self.stream.metadata().map_err(at(&self.path))?.len() != next.end {
            return Err(Error::Changed(self.path.clone()));
        }
        mutate(&self.path, || fs::rename(&draft, self.path.join(STATE)))?;
        #[cfg(test)]
        super::tests::boundary(&self.path)?;
        sync(&self.path)?;
        self.verify(next)
    }
}
