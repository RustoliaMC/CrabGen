//! Grouped coverage for bounded expansion. Hash the physical inventory,
//! including spare sectors, while decoding only the requested records.

use super::{Error, Session, Status, canonical, check_file, present, profile, read_slot};
use crate::{
    WORLD_LIMIT,
    action::Cancellation,
    profile::Dimension,
    save::{Store, journal, maintenance},
};
use crabgen_anvil::{ChunkPos, Region, RegionPos};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[cfg(test)]
mod tests;

const MAX_POSITIONS: usize = 54 * 54;
const MAX_REGIONS: usize = 9;
const STORES: [Store; 3] = [Store::Terrain, Store::Entities, Store::Poi];

/// A read-only snapshot of exact requested positions, including any
/// support chosen by the caller. Positions are deduplicated. At most
/// 2,916 distinct chunks and nine region coordinates are accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighborhood {
    dimension: Dimension,
    identity: [u8; 32],
    slots: BTreeMap<(i32, i32), Status>,
}

impl Neighborhood {
    /// Validate a stopped save and its selected slots without taking or
    /// creating a world lock. Confirm this preview under a [`Session`]
    /// before publishing any results.
    ///
    /// # Errors
    /// Rejects unsafe roots, pending transactions, invalid or excessive
    /// positions, corrupt groups, orphaned data and cancellation.
    pub fn preview(
        root: &Path,
        dimension: Dimension,
        positions: impl IntoIterator<Item = ChunkPos>,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        check(stop)?;
        let root = canonical(root)?;
        let profile = profile::Snapshot::read(&root)?;
        let lock = root.join("session.lock");
        if present(&lock, false)? {
            check_file(&lock, false)?;
        }
        let result = Self::scan(&root, dimension, positions, stop)?;
        profile.verify(&root)?;
        Ok(result)
    }

    /// Inspect selected records under the caller's current world lock.
    /// Region headers and external inventories are checked once per store
    /// and region. Known partial records retain their generation status.
    ///
    /// # Errors
    /// Rejects the same failures as [`Self::preview`] and loss of ownership.
    pub fn read(
        session: &Session,
        dimension: Dimension,
        positions: impl IntoIterator<Item = ChunkPos>,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        check(stop)?;
        session.revalidate()?;
        let result = Self::scan(session.root(), dimension, positions, stop)?;
        session.revalidate()?;
        Ok(result)
    }

    /// Get the validated status, or `None` for a position outside this scan.
    #[must_use]
    pub fn status(&self, pos: ChunkPos) -> Option<&Status> {
        self.slots.get(&(pos.z, pos.x))
    }

    /// SHA-256 of the canonical world definition, directory identities,
    /// dimension, normalized positions, file identities and raw MCA/MCC
    /// contents. Claiming a missing session lock leaves this value unchanged.
    #[must_use]
    pub const fn identity(&self) -> [u8; 32] {
        self.identity
    }

    /// Re-read these positions under an exclusive session and reject
    /// any changed source identity, even when the decoded data is equal.
    ///
    /// # Errors
    /// Returns [`Error::Changed`] on a different snapshot and propagates
    /// inspection, ownership and cancellation failures.
    pub fn revalidate(&self, session: &Session, stop: &Cancellation) -> Result<(), Error> {
        let positions = self.slots.keys().map(|&(z, x)| ChunkPos::new(x, z));
        if Self::read(session, self.dimension, positions, stop)? != *self {
            return Err(Error::Changed(session.root().to_owned()));
        }
        Ok(())
    }

    fn scan(
        root: &Path,
        dimension: Dimension,
        positions: impl IntoIterator<Item = ChunkPos>,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        available(root)?;
        let world = journal::world_id(root, dimension).map_err(|e| map_error(root, e))?;
        let mut slots = BTreeMap::new();
        let mut groups = Groups::new();
        for pos in positions {
            check(stop)?;
            if [pos.x, pos.z]
                .into_iter()
                .any(|n| !(-WORLD_LIMIT..WORLD_LIMIT).contains(&(i64::from(n) * 16)))
            {
                return Err(Error::unsupported(
                    root,
                    "Requested chunk outside the supported world",
                ));
            }
            let region = pos.region();
            let group = groups.entry((region.z(), region.x())).or_default();
            group.selected[pos.slot() / 32] |= 1 << (pos.slot() % 32);
            slots.insert((pos.z, pos.x), Status::Absent);
            if slots.len() > MAX_POSITIONS || groups.len() > MAX_REGIONS {
                return Err(Error::unsupported(
                    root,
                    "Expansion supports up to 2916 chunks in nine regions",
                ));
            }
        }
        let mut hash = Sha256::new();
        hash.update(b"CrabGen neighborhood 1\0");
        hash.update(world);
        hash.update(dimension.directory().as_bytes());
        hash.update((groups.len() as u64).to_be_bytes());
        for (&(z, x), group) in &groups {
            hash.update(z.to_be_bytes());
            hash.update(x.to_be_bytes());
            for row in group.selected {
                hash.update(row.to_be_bytes());
            }
        }
        let mut scan = Scan {
            dimension,
            stop,
            slots,
            hash,
        };
        if !groups.is_empty() {
            for store in STORES {
                let folder = root.join(dimension.directory()).join(store.directory());
                scan.store(&folder, store, &mut groups)?;
            }
        }
        check(stop)?;
        available(root)?;
        if journal::world_id(root, dimension).map_err(|e| map_error(root, e))? != world {
            return Err(Error::Changed(root.to_owned()));
        }
        Ok(Self {
            dimension,
            identity: scan.hash.finalize().into(),
            slots: scan.slots,
        })
    }
}

fn map_error(path: &Path, error: journal::Error) -> Error {
    match error {
        journal::Error::Session(inner) => inner,
        journal::Error::Region(inner) => Error::save(path, inner),
        journal::Error::Changed(path) => Error::Changed(path),
        journal::Error::Cancelled => Error::Cancelled,
        journal::Error::Io { path, source } => Error::io("Read neighborhood", &path, source),
        other => Error::unsupported(path, other.to_string()),
    }
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn available(root: &Path) -> Result<(), Error> {
    if maintenance::pending(root).map_err(|e| Error::unsupported(root, e.to_string()))? {
        return Err(Error::unsupported(
            root,
            "Resolve pending world transactions before expansion",
        ));
    }
    Ok(())
}

#[derive(Default)]
struct Group {
    selected: [u32; 32],
    terrain: [u32; 32],
}

type Groups = BTreeMap<(i32, i32), Group>;

struct Scan<'a> {
    dimension: Dimension,
    stop: &'a Cancellation,
    slots: BTreeMap<(i32, i32), Status>,
    hash: Sha256,
}

impl Scan<'_> {
    fn store(&mut self, folder: &Path, store: Store, groups: &mut Groups) -> Result<(), Error> {
        check(self.stop)?;
        let exists = present(folder, true)?;
        self.hash.update([u8::from(exists)]);
        if !exists {
            return Ok(());
        }
        let mut external = sidecars(folder, groups, self.stop)?;
        for (&(z, x), group) in groups {
            check(self.stop)?;
            let region = RegionPos::new(x, z).ok_or_else(|| Error::Changed(folder.to_owned()))?;
            let path = folder.join(region.file_name());
            let identity = journal::source_identity(&path, Some(region), self.stop)
                .map_err(|e| map_error(&path, e))?;
            self.hash.update([u8::from(identity.is_some())]);
            let Some(id) = identity else {
                continue;
            };
            self.hash.update(id);
            let mut file = Region::open(&path).map_err(|e| Error::save(&path, e))?;
            let entries = file.entries().collect::<Vec<_>>();
            self.hash.update((entries.len() as u64).to_be_bytes());
            for entry in entries {
                check(self.stop)?;
                let pos = entry.pos;
                let row = pos.slot() / 32;
                let bit = 1 << (pos.slot() % 32);
                if store == Store::Terrain {
                    group.terrain[row] |= bit;
                } else if group.terrain[row] & bit == 0 {
                    return Err(Error::unsupported(
                        &path,
                        format!("Orphan record at chunk ({}, {})", pos.x, pos.z),
                    ));
                }
                if entry.external {
                    let sidecar = folder.join(sidecar_name(pos));
                    if !external.remove(&(pos.z, pos.x)) {
                        return Err(Error::Changed(sidecar));
                    }
                    let id = journal::source_identity(&sidecar, None, self.stop)
                        .map_err(|e| map_error(&sidecar, e))?
                        .ok_or_else(|| Error::Changed(sidecar.clone()))?;
                    self.hash.update((pos.slot() as u64).to_be_bytes());
                    self.hash.update(id);
                }
                if group.selected[row] & bit != 0 {
                    let status = read_slot(&mut file, &path, pos, store, self.dimension)?;
                    if store == Store::Terrain {
                        self.slots.insert((pos.z, pos.x), status);
                    }
                }
            }
        }
        if let Some(&(z, x)) = external.first() {
            let path = folder.join(sidecar_name(ChunkPos::new(x, z)));
            return Err(Error::unsupported(
                &path,
                "Sidecar has no matching external record",
            ));
        }
        Ok(())
    }
}

fn sidecar_name(pos: ChunkPos) -> String {
    format!("c.{}.{}.mcc", pos.x, pos.z)
}

// Small folders need only one enumeration. For a huge save, stop scanning
// unrelated names and probe the exact bounded set of potential sidecars.
fn sidecars(
    folder: &Path,
    groups: &Groups,
    stop: &Cancellation,
) -> Result<BTreeSet<(i32, i32)>, Error> {
    let error = |e| Error::io("Read region directory", folder, e);
    let mut result = BTreeSet::new();
    for (index, item) in fs::read_dir(folder).map_err(error)?.enumerate() {
        check(stop)?;
        if index >= groups.len() * 1024 {
            return direct(folder, groups, stop);
        }
        let path = item.map_err(error)?.path();
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("mcc") {
            continue;
        }
        let Ok(pos) = super::parse_sidecar(&path) else {
            continue;
        };
        let region = pos.region();
        if groups.contains_key(&(region.z(), region.x())) {
            result.insert((pos.z, pos.x));
        }
    }
    Ok(result)
}

fn direct(
    folder: &Path,
    groups: &Groups,
    stop: &Cancellation,
) -> Result<BTreeSet<(i32, i32)>, Error> {
    let mut result = BTreeSet::new();
    for &(z, x) in groups.keys() {
        for dz in 0..32 {
            check(stop)?;
            for dx in 0..32 {
                let pos = ChunkPos::new(x * 32 + dx, z * 32 + dz);
                if present(&folder.join(sidecar_name(pos)), false)? {
                    result.insert((pos.z, pos.x));
                }
            }
        }
    }
    Ok(result)
}
