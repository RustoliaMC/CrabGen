//! Java FileChannel-compatible byte-range locking and file identity checks.
use super::Error;
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
};

const NAME: &str = "session.lock";
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    volume: u64,
    file: u64,
}

impl Identity {
    pub(crate) const fn parts(self) -> [u64; 2] {
        [self.volume, self.file]
    }
}

fn check_kind(path: &Path, metadata: &fs::Metadata, dir: bool) -> Result<(), Error> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(Error::unsupported(
                path,
                "Windows junctions and reparse points are unsupported",
            ));
        }
    }
    if metadata.is_symlink() || (dir && !metadata.is_dir()) || (!dir && !metadata.is_file()) {
        return Err(Error::unsupported(
            path,
            "Expected a regular path without symbolic links",
        ));
    }
    Ok(())
}

pub(crate) fn present(path: &Path, dir: bool) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            check_kind(path, &metadata, dir)?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(Error::io("Inspect path", path, error)),
    }
}

pub(super) fn directory(path: &Path) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path).map_err(|e| Error::io("Check directory", path, e))?;
    check_kind(path, &metadata, true)
}

fn options() -> OpenOptions {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open directory handles and inspect a reparse point itself if it
        // appears between the path check and the open operation.
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    options
}

#[cfg(windows)]
pub(crate) fn identify(file: &File) -> io::Result<(Identity, u64)> {
    let info = winapi_util::file::information(file)?;
    Ok((
        Identity {
            volume: info.volume_serial_number(),
            file: info.file_index(),
        },
        info.number_of_links(),
    ))
}

#[cfg(unix)]
pub(crate) fn identify(file: &File) -> io::Result<(Identity, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((
        Identity {
            volume: metadata.dev(),
            file: metadata.ino(),
        },
        metadata.nlink(),
    ))
}

fn identity(path: &Path, file: &File, dir: bool) -> Result<Identity, Error> {
    let metadata = file
        .metadata()
        .map_err(|e| Error::io("Inspect opened file", path, e))?;
    check_kind(path, &metadata, dir)?;
    let (id, links) =
        super::identify_file(file).map_err(|e| Error::io("Identify file", path, e))?;
    if !dir && links != 1 {
        return Err(Error::unsupported(
            path,
            "Multiple hard links or a detached file make ownership ambiguous",
        ));
    }
    Ok(id)
}

pub(crate) fn check_file(path: &Path, dir: bool) -> Result<Identity, Error> {
    let metadata = fs::symlink_metadata(path).map_err(|e| Error::io("Inspect file", path, e))?;
    check_kind(path, &metadata, dir)?;
    let file = options()
        .open(path)
        .map_err(|e| Error::io("Open for identity check", path, e))?;
    identity(path, &file, dir)
}

#[derive(Debug)]
pub(super) struct Guard {
    file: File,
}

impl Guard {
    pub(super) fn acquire(root: &Path) -> Result<Self, Error> {
        let path = root.join(NAME);
        present(&path, false)?;
        let mut options = options();
        options.write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Keep the file readable and writable by vanilla's open call,
            // but prevent deletion or renaming of the locked file.
            options.share_mode(0x0000_0003);
        }
        let file = options
            .open(&path)
            .map_err(|e| Error::io("Open session lock", &path, e))?;
        identity(&path, &file, false)?;
        claim(&file, &path)?;
        Ok(Self { file })
    }

    pub(super) fn verify(&self, root: &Path) -> Result<(), Error> {
        let path = root.join(NAME);
        if identity(&path, &self.file, false)?.parts() != check_file(&path, false)?.parts() {
            return Err(Error::Changed(path));
        }
        Ok(())
    }
}

#[cfg(windows)]
fn claim(file: &File, path: &Path) -> Result<(), Error> {
    use std::fs::TryLockError;
    match file.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(Error::Busy(path.to_owned())),
        Err(TryLockError::Error(e)) => Err(Error::io("Take exclusive session lock", path, e)),
    }
}

#[cfg(target_os = "linux")]
fn claim(file: &File, path: &Path) -> Result<(), Error> {
    use nix::{
        errno::Errno,
        fcntl::{FcntlArg, fcntl},
        libc,
    };
    // Java uses POSIX byte-range locks. Linux flock is independent. OFD
    // locks conflict with Java and survive the close of unrelated handles
    // in this process, including a rejected second ownership attempt.
    let field =
        |n| i16::try_from(n).map_err(|_| Error::unsupported(path, "Unsupported lock field width"));
    let range = libc::flock {
        l_type: field(libc::F_WRLCK)?,
        l_whence: field(libc::SEEK_SET)?,
        l_start: 0,
        l_len: 0,
        l_pid: 0,
    };
    match fcntl(file, FcntlArg::F_OFD_SETLK(&range)) {
        Ok(_) => Ok(()),
        Err(Errno::EACCES | Errno::EAGAIN) => Err(Error::Busy(path.to_owned())),
        Err(errno) => Err(Error::io(
            "Take exclusive OFD session lock",
            path,
            errno.into(),
        )),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn claim(_file: &File, path: &Path) -> Result<(), Error> {
    Err(Error::unsupported(
        path,
        "Writer sessions require Windows or Linux byte-range locking",
    ))
}
