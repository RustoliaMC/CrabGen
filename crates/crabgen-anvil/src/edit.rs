//! Explicit, recoverable edits of one existing region and its sidecars.
mod identity;
mod journal;
mod session;
#[cfg(test)]
mod tests;

use crate::{ChunkPos, Compression, Error, ErrorKind, Limits, Region, RegionWriter, SLOTS};
use identity::{Record, Snapshot};
use journal::Journal;
use session::Session;
use std::path::{Path, PathBuf};

/// Logical sizes include the MCA and all referenced MCC payloads, in bytes.
/// Filesystem metadata, allocation rounding and previously existing hard
/// links are outside these figures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditReport {
    /// Total bytes in the original set.
    pub before_bytes: u64,
    /// Total bytes in the verified compact set.
    pub after_bytes: u64,
    /// Peak additional logical storage, including the journal. Backups are
    /// hard links to existing files and require directory entries only.
    pub staging_bytes: u64,
    /// Number of occupied slots after publication.
    pub records: usize,
    /// Insertions and replacements submitted by the caller.
    pub writes: usize,
    /// Previously occupied entries explicitly removed.
    pub deletions: usize,
}

impl EditReport {
    /// Logical reduction in size, zero if the set grows.
    #[must_use]
    pub const fn reclaimed_bytes(self) -> u64 {
        self.before_bytes.saturating_sub(self.after_bytes)
    }
}

/// Result of checking a single region's transaction workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// No incomplete work.
    Clean,
    /// Discarded private staging files. Publication had not started.
    Discarded,
    /// Verified and restored the pre-edit files.
    Restored,
    /// Publication was committed. Verified the new files and completed cleanup.
    Committed,
}

/// Exclusive editor for an existing region. Submit at most one change per
/// position. All other records keep their exact stored bytes and timestamps.
/// An empty edit compacts the region.
///
/// Keep the world stopped and the directory under exclusive control. A
/// persistent sibling directory `.r.x.z.mca.crabgen` contains the advisory
/// lock and private transaction files. Dropping an editor releases the
/// lock but leaves incomplete work for [`Self::recover`].
///
/// # Example
///
/// ```
/// use crabgen_anvil::{ChunkPos, Compression, Limits, Region, RegionEdit, RegionWriter};
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # let dir = tempfile::tempdir()?;
/// # let path = dir.path().join("r.0.0.mca");
/// # RegionWriter::create(&path)?.finish()?;
/// let pos = ChunkPos::new(0, 0);
/// let mut edit = RegionEdit::open(&path, Limits::default())?;
/// edit.write(pos, 123, Compression::Zlib, b"replacement")?;
/// let staged = edit.prepare()?;
/// assert_eq!(staged.report().records, 1);
/// staged.commit()?;
/// let mut file = Region::open(&path)?;
/// assert_eq!(file.read(pos, Limits::default())?.as_deref(), Some(b"replacement".as_slice()));
/// # Ok(()) }
/// ```
#[derive(Debug)]
#[must_use = "commit or abort the edit explicitly"]
pub struct RegionEdit {
    session: Session,
    source: Region,
    original: Snapshot,
    writer: RegionWriter,
    touched: Vec<bool>,
    limits: Limits,
    writes: usize,
    deletions: usize,
    failed: bool,
}

impl RegionEdit {
    /// Acquire the writer lock, validate every stream under the given limits
    /// and start a compact copy on the destination filesystem.
    ///
    /// # Errors
    ///
    /// Rejects malformed records, stale sidecars, concurrent editors,
    /// unfinished transactions and filesystem failures.
    pub fn open(path: impl AsRef<Path>, limits: Limits) -> Result<Self, Error> {
        let session = Session::acquire(path.as_ref())?;
        session.require_clean()?;
        let mut source = Region::open(&session.path)?;
        let original = Snapshot::read(&session.path, &mut source, limits)?;
        let writer = session.create_writer()?;
        Ok(Self {
            session,
            source,
            original,
            writer,
            touched: vec![false; usize::from(SLOTS)],
            limits,
            writes: 0,
            deletions: 0,
            failed: false,
        })
    }

    /// Recover the last complete set after a failed or interrupted operation.
    /// Safe to repeat after interruption. Requires exclusive access.
    ///
    /// # Errors
    ///
    /// Stops on conflicting contents, an invalid journal, a busy writer or I/O failure.
    pub fn recover(path: impl AsRef<Path>) -> Result<Recovery, Error> {
        Session::acquire(path.as_ref())?.recover()
    }

    /// Metadata for the original input, before any edits.
    #[must_use]
    pub fn source(&self) -> &Region {
        &self.source
    }

    fn start(&mut self, pos: ChunkPos) -> Result<(), Error> {
        let error = |kind| Error::new(&self.session.path, Some(pos), kind);
        if self.failed {
            return Err(error(ErrorKind::FailedWrite));
        }
        self.failed = true;
        if pos.region() != self.source.pos() {
            return Err(error(ErrorKind::WrongRegion));
        }
        if std::mem::replace(&mut self.touched[pos.slot()], true) {
            return Err(error(ErrorKind::Duplicate));
        }
        Ok(())
    }

    /// Insert or replace a decoded record with an explicit Unix timestamp.
    ///
    /// # Errors
    ///
    /// Rejects empty data, wrong or repeated positions, over-budget data,
    /// codec and filesystem failures. A failed change poisons this edit.
    pub fn write(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        codec: Compression,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.start(pos)?;
        let error = |kind| Error::new(&self.session.path, Some(pos), kind);
        if bytes.is_empty() || bytes.len() > i32::MAX as usize {
            return Err(error(ErrorKind::InvalidLength));
        }
        if bytes.len() > self.limits.max_decoded {
            return Err(error(ErrorKind::DecodedLimit));
        }
        if codec == Compression::None {
            return self.stage(pos, timestamp, codec, bytes);
        }
        let payload = codec.encode(bytes).map_err(error)?;
        self.stage(pos, timestamp, codec, &payload)
    }

    /// Insert or replace an already encoded record. The bytes are retained
    /// exactly. The stream is validated when the staged copy is reopened.
    ///
    /// # Errors
    ///
    /// Rejects invalid positions, duplicate changes, oversized stored data
    /// and I/O failures. A failed change poisons this edit.
    pub fn write_raw(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        codec: Compression,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.start(pos)?;
        self.stage(pos, timestamp, codec, bytes)
    }

    fn stage(
        &mut self,
        pos: ChunkPos,
        timestamp: u32,
        codec: Compression,
        bytes: &[u8],
    ) -> Result<(), Error> {
        if bytes.len() > self.limits.max_stored {
            return Err(Error::new(
                &self.session.path,
                Some(pos),
                ErrorKind::StoredLimit,
            ));
        }
        self.writer.write_raw(pos, timestamp, codec, bytes)?;
        self.original.records[pos.slot()] = Some(Record::replacement(timestamp, codec, bytes));
        self.writes += 1;
        self.failed = false;
        Ok(())
    }

    /// Remove one entry. Returns false if it was already absent. Even an
    /// absent position counts as submitted for duplicate detection.
    ///
    /// # Errors
    ///
    /// Rejects wrong or repeated positions and failed edits.
    pub fn delete(&mut self, pos: ChunkPos) -> Result<bool, Error> {
        self.start(pos)?;
        let existed = self.original.records[pos.slot()].take().is_some();
        self.deletions += usize::from(existed);
        self.failed = false;
        Ok(existed)
    }

    /// Finalize and reopen the staged output, validating all payloads,
    /// their timestamps and identities. No live records are changed.
    ///
    /// # Errors
    ///
    /// Returns a stream, verification, sync or I/O failure. Recover before
    /// reopening the region for editing after a failure.
    pub fn prepare(mut self) -> Result<PreparedEdit, Error> {
        if self.failed {
            return Err(Error::new(&self.session.path, None, ErrorKind::FailedWrite));
        }
        for slot in 0..SLOTS {
            let pos = self.source.pos().chunk(slot);
            let old = self.source.entry(pos)?;
            if old.is_none() && self.original.records[usize::from(slot)].is_none() {
                self.writer
                    .retain_timestamp(slot, self.source.timestamp(pos)?);
            }
            if self.touched[usize::from(slot)] {
                continue;
            }
            if let Some(entry) = old {
                let payload = self
                    .source
                    .read_raw(pos, self.limits)?
                    .ok_or_else(|| Error::new(&self.session.path, Some(pos), ErrorKind::Changed))?;
                self.writer.retain(entry, &payload)?;
            }
        }
        self.writer.finish()?;
        let staged = self.session.staged_path();
        let mut output = Region::open(&staged)?;
        let updated = Snapshot::read(&staged, &mut output, self.limits)?;
        for slot in 0..SLOTS {
            let i = usize::from(slot);
            let pos = output.pos().chunk(slot);
            let old_vacant = self.source.entry(pos)?.is_none();
            let timestamp = if old_vacant {
                self.source.timestamp(pos)?
            } else {
                0
            };
            if updated.records[i] != self.original.records[i]
                || (updated.records[i].is_none() && output.timestamp(pos)? != timestamp)
            {
                return Err(Error::new(
                    &staged,
                    Some(output.pos().chunk(slot)),
                    ErrorKind::Verification,
                ));
            }
        }
        identity::verify(&self.session.path, self.source.pos(), &self.original.files)?;
        let journal = Journal {
            old: self.original.files,
            new: updated.files,
        };
        let after_bytes = journal.new.values().map(|file| file.len).sum::<u64>();
        let report = EditReport {
            before_bytes: journal.old.values().map(|file| file.len).sum(),
            after_bytes,
            staging_bytes: after_bytes + journal.len() as u64,
            records: output.entries().count(),
            writes: self.writes,
            deletions: self.deletions,
        };
        Ok(PreparedEdit {
            session: self.session,
            staged,
            journal,
            report,
        })
    }

    /// Prepare and commit one compacted region.
    ///
    /// # Errors
    ///
    /// Propagates preparation and publication failures. After any failure
    /// call [`Self::recover`] to determine which set survived.
    pub fn commit(self) -> Result<EditReport, Error> {
        self.prepare()?.commit()
    }

    /// Discard private work and release the lock without publishing.
    ///
    /// # Errors
    ///
    /// Returns cleanup failures. Retry with [`Self::recover`].
    pub fn abort(self) -> Result<(), Error> {
        drop(self.writer);
        self.session.discard()
    }
}

/// A verified, unpublished output. The original remains locked against other
/// editors. Keep the staged files read-only. Closing without an explicit
/// decision leaves only unpublished work for [`RegionEdit::recover`].
#[derive(Debug)]
#[must_use = "commit or abort the staged edit explicitly"]
pub struct PreparedEdit {
    session: Session,
    staged: PathBuf,
    journal: Journal,
    report: EditReport,
}

impl PreparedEdit {
    /// Canonical staged MCA path. Sidecars are in the same directory.
    #[must_use]
    pub fn staged_path(&self) -> &Path {
        &self.staged
    }

    /// Verified logical storage requirements and change counts.
    #[must_use]
    pub fn report(&self) -> EditReport {
        self.report
    }

    /// Publish all changes and sync the transaction decision. Rechecks both
    /// the original and staged sets before changing any live file.
    ///
    /// # Errors
    ///
    /// An error can indicate incomplete cleanup after successful publication.
    /// Use [`RegionEdit::recover`] before deciding whether to retry.
    pub fn commit(self) -> Result<EditReport, Error> {
        self.session.publish(&self.journal)?;
        Ok(self.report)
    }

    /// Release private staging without modifying the original.
    ///
    /// # Errors
    ///
    /// Returns cleanup failures. Retry with [`RegionEdit::recover`].
    pub fn abort(self) -> Result<(), Error> {
        self.session.discard()
    }
}
