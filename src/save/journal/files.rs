//! Canonical numeric file keys and identity-bound previews.
use super::{
    Cancellation, DIRECTORY, Dimension, Error, Plan, STORES, Scope, Store, Summary, io_error,
    pending, session,
};
use crate::save::{GENERATION, LEVEL};
use crabgen_anvil::{ChunkPos, Limits, Region, RegionPos};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAIN: u16 = 1024;
const WIDTH: u16 = MAIN + 1;
const MAX_REGION: u64 = (0x00ff_ffff + 255) * 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key(u16);

impl Key {
    pub(super) const COUNT: u16 = 3 * WIDTH;

    pub(super) fn new(id: u16) -> Option<Self> {
        (id < Self::COUNT).then_some(Self(id))
    }
    pub(super) fn id(self) -> u16 {
        self.0
    }
    pub(super) fn main(self) -> bool {
        self.0 % WIDTH == MAIN
    }

    pub(super) fn primary(store: Store) -> Self {
        Self(match store {
            Store::Terrain => MAIN,
            Store::Entities => WIDTH + MAIN,
            Store::Poi => 2 * WIDTH + MAIN,
        })
    }
    pub(super) fn external(store: Store, pos: ChunkPos) -> Result<Self, Error> {
        let slot = u16::try_from(pos.slot()).map_err(|_| Error::Target(pos))?;
        Ok(Self(Self::primary(store).0 - MAIN + slot))
    }
    pub(super) fn slot(self) -> usize {
        usize::from(self.0 % WIDTH)
    }
    pub(super) fn store(self) -> Store {
        STORES[usize::from(self.0 / WIDTH)]
    }

    fn pos(self, region: RegionPos) -> ChunkPos {
        let slot = i32::from(self.0 % WIDTH);
        ChunkPos::new(region.x() * 32 + slot % 32, region.z() * 32 + slot / 32)
    }

    pub(super) fn deleted(self, scope: &Scope) -> bool {
        !self.main() && scope.removes(usize::from(self.0 % WIDTH))
    }

    pub(super) fn limit(self) -> u64 {
        if self.main() {
            MAX_REGION
        } else {
            Limits::default().max_stored as u64
        }
    }

    pub(super) fn path(self, root: &Path, scope: &Scope) -> PathBuf {
        let parent = root
            .join(scope.dimension.directory())
            .join(self.store().directory());
        self.local(&parent, scope)
    }

    pub(super) fn local(self, parent: &Path, scope: &Scope) -> PathBuf {
        if self.main() {
            return parent.join(scope.region.file_name());
        }
        let pos = self.pos(scope.region);
        parent.join(format!("c.{}.{}.mcc", pos.x, pos.z))
    }

    pub(super) fn backup(self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.old", self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub identity: [u64; 2],
    pub len: u64,
    pub hash: [u8; 32],
}

impl Stamp {
    pub(super) fn read(path: &Path, max: u64, linked: bool) -> Result<Self, Error> {
        Self::read_cancellable(path, max, linked, None)
    }

    fn read_cancellable(
        path: &Path,
        max: u64,
        linked: bool,
        stop: Option<&Cancellation>,
    ) -> Result<Self, Error> {
        if !session::present(path, false)? {
            return Err(Error::Changed(path.to_owned()));
        }
        let file = File::open(path).map_err(io_error(path))?;
        let (id, links) = session::identify_file(&file).map_err(io_error(path))?;
        let len = file.metadata().map_err(io_error(path))?.len();
        // One live file, an outer rollback link, and possibly an inner
        // Anvil rollback link. No other hard links are admitted.
        if len == 0 || len > max || !(1..=if linked { 3 } else { 1 }).contains(&links) {
            return Err(Error::Changed(path.to_owned()));
        }
        let mut input = file.take(len + 1);
        let mut hash = Sha256::new();
        let mut buffer = [0; 8192];
        loop {
            cancelled(stop)?;
            let n = input.read(&mut buffer).map_err(io_error(path))?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if input.limit() != 1 {
            return Err(Error::Changed(path.to_owned()));
        }
        Ok(Self {
            identity: id.parts(),
            len,
            hash: hash.finalize().into(),
        })
    }

    pub(super) fn same_bytes(self, other: Self) -> bool {
        self.len == other.len && self.hash == other.hash
    }
}

pub(super) type Files = BTreeMap<Key, Stamp>;

// Bind a read-only neighborhood to the same file identities used by
// journal preflight, including absent primaries with unfinished scratch.
pub(in crate::save) fn source_identity(
    path: &Path,
    primary: Option<RegionPos>,
    stop: &Cancellation,
) -> Result<Option<[u8; 32]>, Error> {
    let max = if let Some(region) = primary {
        idle(path, region)?;
        MAX_REGION
    } else {
        Limits::default().max_stored as u64
    };
    if !session::present(path, false)? {
        return Ok(None);
    }
    #[cfg(windows)]
    if fs::canonicalize(path).map_err(io_error(path))?.file_name() != path.file_name() {
        return Err(Error::Invalid(path.to_owned()));
    }
    let stamp = Stamp::read_cancellable(path, max, false, Some(stop))?;
    let mut hash = Sha256::new();
    for word in stamp.identity {
        hash.update(word.to_be_bytes());
    }
    hash.update(stamp.len.to_be_bytes());
    hash.update(stamp.hash);
    Ok(Some(hash.finalize().into()))
}

pub(super) fn world(root: &Path, dimension: Dimension) -> Result<[u8; 32], Error> {
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(root.as_os_str().as_encoded_bytes()));
    let directory = root.join(dimension.directory());
    for dir in [
        root.to_owned(),
        root.join("data"),
        root.join("data/minecraft"),
        root.join("dimensions"),
        root.join("dimensions/minecraft"),
        directory.clone(),
    ]
    .into_iter()
    .chain(STORES.map(|store| directory.join(store.directory())))
    {
        let exists = session::present(&dir, true)?;
        hash.update([u8::from(exists)]);
        if exists {
            for word in session::check_file(&dir, true)?.parts() {
                hash.update(word.to_be_bytes());
            }
        }
    }
    for name in [LEVEL, GENERATION] {
        let stamp = Stamp::read(
            &root.join(name),
            crabgen_nbt::Limits::default().max_compressed_bytes as u64,
            false,
        )?;
        for word in stamp.identity {
            hash.update(word.to_be_bytes());
        }
        hash.update(stamp.hash);
    }
    Ok(hash.finalize().into())
}

pub(super) fn cancelled(stop: Option<&Cancellation>) -> Result<(), Error> {
    if stop.is_some_and(Cancellation::cancelled) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

// Never recover an independent Anvil edit under a new world journal.
fn idle(path: &Path, region: RegionPos) -> Result<(), Error> {
    let dir = path.with_file_name(format!(".{}.crabgen", region.file_name()));
    if session::present(&dir, true)? {
        for entry in fs::read_dir(&dir).map_err(io_error(&dir))? {
            let item = entry.map_err(io_error(&dir))?;
            if item.file_name() != "lock" {
                return Err(Error::Pending(dir));
            }
            let lock = item.path();
            session::check_file(&lock, false)?;
            let expected = format!("CrabGen Anvil 1\n{}\n", region.file_name());
            let mut bytes = Vec::new();
            File::open(&lock)
                .and_then(|f| f.take(expected.len() as u64 + 1).read_to_end(&mut bytes))
                .map_err(io_error(&lock))?;
            if bytes != expected.as_bytes() {
                return Err(Error::Invalid(lock));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Preview,
    Staged,
    Published,
    Rollback,
}

fn workspace(path: &Path, region: RegionPos, view: View) -> Result<(), Error> {
    if matches!(view, View::Preview | View::Published) {
        return idle(path, region);
    }
    let dir = path.with_file_name(format!(".{}.crabgen", region.file_name()));
    if session::present(&dir, true)? {
        for name in ["lock", "draft", "undo", "done"] {
            let file = dir.join(name);
            if session::present(&file, false)? {
                session::check_file(&file, false)?;
            }
        }
        for name in ["staged", "backup"] {
            let scratch = dir.join(name);
            if session::present(&scratch, true)? {
                for item in fs::read_dir(&scratch).map_err(io_error(&scratch))? {
                    let file = item.map_err(io_error(&scratch))?.path();
                    if !session::present(&file, false)? {
                        return Err(Error::Changed(file));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn inventory(
    root: &Path,
    scope: &Scope,
    stop: Option<&Cancellation>,
    view: View,
) -> Result<Files, Error> {
    let mut files = Files::new();
    for index in 0..3 {
        let main = Key(index * WIDTH + MAIN);
        let path = main.path(root, scope);
        let folder = path.parent().ok_or_else(|| Error::Invalid(path.clone()))?;
        if !session::present(folder, true)? {
            continue;
        }
        workspace(&path, scope.region, view)?;
        for slot in 0..=MAIN {
            cancelled(stop)?;
            let key = Key(index * WIDTH + slot);
            let file = key.path(root, scope);
            if session::present(&file, false)? {
                files.insert(
                    key,
                    Stamp::read_cancellable(&file, key.limit(), view == View::Rollback, stop)?,
                );
            }
        }
    }
    Ok(files)
}

impl Plan {
    pub(super) fn preview(
        root: &Path,
        scope: Scope,
        stop: Option<&Cancellation>,
    ) -> Result<Self, Error> {
        cancelled(stop)?;
        session::inspect(root)?;
        let root = fs::canonicalize(root).map_err(io_error(root))?;
        super::reject_expansion(&root)?;
        if pending(&root)? {
            return Err(Error::Pending(root.join(DIRECTORY)));
        }
        let world = world(&root, scope.dimension)?;
        let before = inventory(&root, &scope, stop, View::Preview)?;
        Self::evaluate(&root, scope, world, before, stop, |_, _, _| false)
    }

    // A dimension-wide scan already enumerated the directory once. Avoid
    // statting 3,072 missing sidecars again for each previewed coordinate.
    // Applying the plan always performs an independent inventory under lock.
    pub(in crate::save) fn scan(
        root: &Path,
        dimension: Dimension,
        region: RegionPos,
        world: [u8; 32],
        catalog: &[(Store, Option<ChunkPos>)],
        stop: &Cancellation,
        mut select: impl FnMut(ChunkPos, &session::Status, Option<u64>) -> bool,
    ) -> Result<Self, Error> {
        let scope = Scope {
            dimension,
            region,
            removed: [0; 32],
        };
        let mut before = Files::new();
        for &(store, pos) in catalog {
            cancelled(Some(stop))?;
            let start = match store {
                Store::Terrain => 0,
                Store::Entities => WIDTH,
                Store::Poi => 2 * WIDTH,
            };
            let slot = if let Some(chunk) = pos {
                if chunk.region() != region {
                    return Err(Error::Target(chunk));
                }
                u16::try_from(chunk.slot()).map_err(|_| Error::Target(chunk))?
            } else {
                MAIN
            };
            let key = Key(start + slot);
            let path = key.path(root, &scope);
            if key.main() {
                idle(&path, region)?;
            }
            let stamp = Stamp::read(&path, key.limit(), false)?;
            if before.insert(key, stamp).is_some() {
                return Err(Error::Invalid(path));
            }
        }
        Self::evaluate(root, scope, world, before, Some(stop), &mut select)
    }

    pub(super) fn evaluate(
        root: &Path,
        mut scope: Scope,
        world: [u8; 32],
        before: Files,
        stop: Option<&Cancellation>,
        mut select: impl FnMut(ChunkPos, &session::Status, Option<u64>) -> bool,
    ) -> Result<Self, Error> {
        if before.is_empty() {
            return Err(Error::Empty);
        }
        let mut summary = Summary {
            before_bytes: before.values().map(|s| s.len).sum(),
            ..Summary::default()
        };
        let mut terrain = [false; 1024];
        for &key in before.keys().filter(|k| k.main()) {
            let path = key.path(root, &scope);
            let mut region = Region::open(&path)?;
            summary.regions += 1;
            summary.after_bytes += 8192;
            for entry in region.entries().collect::<Vec<_>>() {
                cancelled(stop)?;
                let pos = entry.pos;
                let (status, inhabited) =
                    session::slot_info(&mut region, &path, pos, key.store(), scope.dimension)?;
                if key.store() == Store::Terrain && select(pos, &status, inhabited) {
                    let slot = pos.slot();
                    scope.removed[slot / 32] |= 1 << (slot % 32);
                }
                let target = scope.removes(pos.slot());
                if key.store() == Store::Terrain {
                    if target && status != session::Status::Full {
                        return Err(Error::Target(pos));
                    }
                    terrain[pos.slot()] = true;
                    summary.chunks += 1;
                    summary.removed_chunks += u32::from(target);
                } else if !terrain[pos.slot()] {
                    return Err(Error::Target(pos));
                }
                summary.records += 1;
                summary.sidecars += u32::from(entry.external);
                if target {
                    summary.deletions += 1;
                } else {
                    summary.after_bytes += if entry.external {
                        4096 + entry.stored_len
                    } else {
                        (entry.stored_len + 5).div_ceil(4096) * 4096
                    };
                }
            }
        }
        for slot in 0..MAIN {
            if scope.removes(usize::from(slot)) && !terrain[usize::from(slot)] {
                return Err(Error::Target(Key(slot).pos(scope.region)));
            }
        }
        if before.len() as u64 != u64::from(summary.regions + summary.sidecars) {
            return Err(Error::Changed(root.join(scope.dimension.directory())));
        }
        Ok(Self {
            scope,
            summary,
            world,
            before,
        })
    }
}
