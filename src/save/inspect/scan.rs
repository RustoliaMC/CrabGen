//! Enumerate existing store directories one at a time. Empty parts of a
//! selection are counted without opening every possible region path.
use super::{
    Cancellation, ChunkPos, Dimension, Error, Issue, Path, Problem, Region, Report, Selection,
    Store, check, open, session,
};
use crate::save::{RecordError, SaveError, session::Status};
use crabgen_anvil::{ErrorKind, RegionPos};
use std::{fs, io};

/// Inspect full and partial terrain plus each optional store. Without a
/// selection, inventory all allocated slots. With a selection, decode only
/// its occupied slots and count absent terrain. Use [`super::missing`] for
/// exact gap locations, including entirely absent files.
///
/// The callback receives one issue at a time in filesystem-dependent order.
/// Keep only the diagnostics needed for display. A file header failure
/// accounts for every selected slot under that header as unresolved terrain
/// and does not interrupt other files.
///
/// # Errors
/// Rejects an unsupported world, unreadable directories, cancellation or
/// inconsistent counts. Earlier callbacks are not rolled back.
pub fn scan(
    root: &Path,
    dimension: Dimension,
    area: Option<&Selection>,
    stop: &Cancellation,
    report: impl FnMut(Issue),
) -> Result<Report, Error> {
    with_progress(root, dimension, area, stop, report, |_| {})
}

pub(crate) fn with_progress(
    root: &Path,
    dimension: Dimension,
    area: Option<&Selection>,
    stop: &Cancellation,
    report: impl FnMut(Issue),
    mut publish: impl FnMut(Report),
) -> Result<Report, Error> {
    check(stop)?;
    session::inspect(root)?;
    let folder = root.join(dimension.directory());
    let mut reader = Reader {
        area,
        stop,
        dimension,
        folder: &folder,
        totals: Report::default(),
        report,
    };
    for store in [Store::Terrain, Store::Entities, Store::Poi] {
        reader.store(store, &mut publish)?;
    }
    check(stop)?;
    let mut totals = reader.totals;
    if let Some(area) = area {
        let requested = area.chunk_count();
        totals.requested = Some(requested);
        totals.missing = Some(
            requested
                .checked_sub(totals.full + totals.partial + totals.unresolved)
                .ok_or_else(|| Error::Changed(folder.clone()))?,
        );
    }
    check(stop)?;
    Ok(totals)
}

struct Reader<'a, F> {
    area: Option<&'a Selection>,
    stop: &'a Cancellation,
    dimension: Dimension,
    folder: &'a Path,
    totals: Report,
    report: F,
}

impl<F: FnMut(Issue)> Reader<'_, F> {
    fn store(&mut self, store: Store, publish: &mut impl FnMut(Report)) -> Result<(), Error> {
        let folder = self.folder.join(store.directory());
        let failure = |source| Error::Directory {
            path: folder.clone(),
            source,
        };
        let entries = match fs::read_dir(&folder) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(failure(e)),
        };
        let mut cache = Owner::default();
        for file in entries {
            check(self.stop)?;
            let path = file.map_err(failure)?.path();
            let Some(extension) = path.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if extension.eq_ignore_ascii_case("mca") {
                let before = self.totals.regions;
                self.region(&path, store)?;
                if self.totals.regions != before {
                    publish(self.totals);
                }
            } else if extension.eq_ignore_ascii_case("mcc") {
                self.sidecar(&path, store, &mut cache)?;
            }
        }
        Ok(())
    }

    fn region(&mut self, path: &Path, store: Store) -> Result<(), Error> {
        let key = match RegionPos::parse(path) {
            Ok(key) => key,
            Err(e) => {
                self.issue(store, path, None, Problem::Unsupported(e.into()));
                return Ok(());
            }
        };
        let selected = self.area.map_or(1024, |a| {
            a.rows(key).iter().map(|r| u64::from(r.count_ones())).sum()
        });
        if selected == 0 {
            return Ok(());
        }
        self.totals.regions += 1;
        let mut region = match open(path) {
            Ok(Some(region)) => region,
            Ok(None) => return Err(Error::Changed(path.to_owned())),
            Err(error) => {
                if store == Store::Terrain {
                    self.totals.unresolved += selected;
                }
                let pos = if let Error::Region(e) = &error {
                    e.pos
                } else {
                    None
                };
                self.issue(store, path, pos, problem(error));
                return Ok(());
            }
        };
        self.entries(path, store, &mut region)
    }

    fn entries(&mut self, path: &Path, store: Store, region: &mut Region) -> Result<(), Error> {
        // A bad terrain header has its own diagnostic. Do not infer orphans
        // when its allocation table could not be read.
        let terrain = if store == Store::Terrain {
            Header::Unknown
        } else {
            Header::read(
                &self
                    .folder
                    .join(Store::Terrain.directory())
                    .join(region.pos().file_name()),
            )
        };
        let occupied = region
            .entries()
            .filter(|entry| self.area.is_none_or(|a| a.contains(entry.pos)))
            .collect::<Vec<_>>();
        for entry in occupied {
            check(self.stop)?;
            let pos = entry.pos;
            if terrain.orphan(pos, false)? {
                self.issue(store, path, Some(pos), Problem::Orphan);
            }
            if entry.external {
                let external = path.with_file_name(format!("c.{}.{}.mcc", pos.x, pos.z));
                if let Err(e) = session::check_file(&external, false) {
                    if store == Store::Terrain {
                        self.totals.unresolved += 1;
                    }
                    self.issue(store, &external, Some(pos), problem(e.into()));
                    continue;
                }
            }
            match session::read_slot(region, path, pos, store, self.dimension) {
                Ok(Status::Absent) => return Err(Error::Changed(path.to_owned())),
                Ok(Status::Full) => match store {
                    Store::Terrain => self.totals.full += 1,
                    Store::Entities => self.totals.entities += 1,
                    Store::Poi => self.totals.poi += 1,
                },
                Ok(Status::Partial(status)) => {
                    self.issue(store, path, Some(pos), Problem::Partial(status));
                }
                Err(e) => {
                    if store == Store::Terrain {
                        self.totals.unresolved += 1;
                    }
                    self.issue(store, path, Some(pos), problem(e.into()));
                }
            }
        }
        Ok(())
    }

    fn sidecar(&mut self, path: &Path, store: Store, owner: &mut Owner) -> Result<(), Error> {
        let pos = match session::parse_sidecar(path) {
            Ok(pos) => pos,
            Err(e) => {
                self.issue(store, path, None, Problem::Unsupported(e.into()));
                return Ok(());
            }
        };
        if self.area.is_some_and(|a| !a.contains(pos)) {
            return Ok(());
        }
        if owner.key != Some(pos.region()) {
            let path = path.with_file_name(pos.region().file_name());
            owner.key = Some(pos.region());
            // Region header failures are reported in the normal .mca pass.
            owner.file = Header::read(&path);
        }
        if owner.file.orphan(pos, true)? {
            self.issue(store, path, Some(pos), Problem::StaleSidecar);
        }
        Ok(())
    }

    fn issue(&mut self, store: Store, path: &Path, pos: Option<ChunkPos>, problem: Problem) {
        match &problem {
            Problem::Partial(_) => self.totals.partial += 1,
            Problem::Corrupt(_) => self.totals.corrupt += 1,
            Problem::Unsupported(_) => self.totals.unsupported += 1,
            Problem::StaleSidecar | Problem::Orphan => self.totals.orphaned += 1,
        }
        let path = match &problem {
            Problem::Corrupt(e) | Problem::Unsupported(e) => anvil(e).map_or(path, |e| &e.path),
            _ => path,
        }
        .to_owned();
        (self.report)(Issue {
            store,
            path,
            pos,
            problem,
        });
    }
}

// Keep a single header when external files are adjacent in directory order.
#[derive(Default)]
struct Owner {
    key: Option<RegionPos>,
    file: Header,
}

#[derive(Default)]
enum Header {
    #[default]
    Unknown,
    Missing,
    Region(Region),
}

impl Header {
    fn read(path: &Path) -> Self {
        match open(path) {
            Ok(Some(region)) => Self::Region(region),
            Ok(None) => Self::Missing,
            Err(_) => Self::Unknown, // Main pass reports the header error.
        }
    }
    fn orphan(&self, pos: ChunkPos, external: bool) -> Result<bool, Error> {
        Ok(match self {
            Self::Unknown => false,
            Self::Missing => true,
            Self::Region(file) => file.entry(pos)?.is_none_or(|e| external && !e.external),
        })
    }
}

fn anvil(error: &Error) -> Option<&crabgen_anvil::Error> {
    match error {
        Error::Region(e) => Some(e),
        Error::World(session::Error::Save { source, .. }) => match source.as_ref() {
            SaveError::Region(e) => Some(e),
            _ => None,
        },
        _ => None,
    }
}

fn problem(error: Error) -> Problem {
    if matches!(
        &error,
        Error::World(
            session::Error::Unsupported { .. }
                | session::Error::Record {
                    source: RecordError::Version(_) | RecordError::Incomplete(_),
                    ..
                }
        )
    ) || anvil(&error).is_some_and(|e| {
        matches!(
            e.kind,
            ErrorKind::UnsupportedCompression(_)
                | ErrorKind::InvalidName
                | ErrorKind::InvalidFile
                | ErrorKind::StoredLimit
                | ErrorKind::DecodedLimit
        )
    }) {
        Problem::Unsupported(error)
    } else {
        Problem::Corrupt(error)
    }
}
