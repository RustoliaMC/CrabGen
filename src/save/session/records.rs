//! Bounded compatibility scan. Traverse existing files to avoid walking
//! millions of empty regions for a large selection.
mod ancillary;
use super::{ChunkPos, Coverage, Error, RecordError, Session, Status, lock};
use crate::{
    action::Cancellation,
    profile::Dimension,
    save::{self, Store},
    selection::{Selection, Shape, Size},
};
use crabgen_anvil::{Limits, Region, RegionPos};
use crabgen_nbt::{Compound, Tag};
use std::{fs, io, path::Path};

const STORES: [Store; 3] = [Store::Terrain, Store::Entities, Store::Poi];

impl Session {
    /// Check one requested position in all three stores. Use [`Self::preflight`]
    /// for a range to avoid opening the same region repeatedly.
    ///
    /// # Errors
    /// Rejects invalid chunk coordinates, mismatched records, orphaned
    /// data, legacy chunks, unsupported stages and session changes.
    pub fn slot(&self, dimension: Dimension, pos: ChunkPos) -> Result<Status, Error> {
        let invalid = || Error::unsupported(self.root(), "Chunk is outside the supported world");
        let [x, z] = [pos.x, pos.z].map(|value| value.checked_mul(16));
        Selection::centered(
            Shape::Square,
            [x.ok_or_else(invalid)?, z.ok_or_else(invalid)?],
            Size::Side(1),
        )
        .map_err(|_| invalid())?;
        self.revalidate()?;
        let root = self.root.join(dimension.directory());
        let mut status = Status::Absent;
        for store in STORES {
            let folder = root.join(store.directory());
            let path = folder.join(pos.region().file_name());
            let mut file = open(&path)?;
            let external = folder.join(sidecar_name(pos));
            if lock::present(&external, false)? {
                validate_sidecar(&external, file.as_ref(), pos)?;
            }
            let Some(region) = &mut file else {
                continue;
            };
            let record = super::read_slot(region, &path, pos, store, dimension)?;
            if store == Store::Terrain {
                status = record;
            } else if record != Status::Absent && status == Status::Absent {
                return Err(orphan(&path, pos));
            }
        }
        self.revalidate()?;
        Ok(status)
    }

    /// Require each requested chunk to be either absent or full.
    /// The caller must also check all support neighbors before writing.
    /// Partial terrain is left intact and blocks the operation.
    ///
    /// # Errors
    /// Stops on cancellation, a partial chunk, incompatible records,
    /// unsafe or unreadable files, orphan data or a session change.
    pub fn preflight(
        &self,
        dimension: Dimension,
        area: &Selection,
        stop: &Cancellation,
    ) -> Result<Coverage, Error> {
        cancelled(stop)?;
        self.revalidate()?;
        let root = self.root.join(dimension.directory());
        let mut full = 0;
        for store in STORES {
            full += scan(&root, dimension, area, store, stop)?;
        }
        cancelled(stop)?;
        let requested = area.chunk_count();
        let missing = requested
            .checked_sub(full)
            .ok_or_else(|| Error::Changed(root.clone()))?;
        self.revalidate()?;
        Ok(Coverage {
            requested,
            full,
            missing,
        })
    }
}

fn cancelled(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn orphan(path: &Path, pos: ChunkPos) -> Error {
    Error::unsupported(
        path,
        format!(
            "Chunk ({}, {}) has data without matching terrain",
            pos.x, pos.z
        ),
    )
}

fn open(path: &Path) -> Result<Option<Region>, Error> {
    if !lock::present(path, false)? {
        return Ok(None);
    }
    lock::check_file(path, false)?;
    Region::open(path)
        .map(Some)
        .map_err(|e| Error::save(path, e))
}

fn scan(
    root: &Path,
    dimension: Dimension,
    area: &Selection,
    store: Store,
    stop: &Cancellation,
) -> Result<u64, Error> {
    let folder = root.join(store.directory());
    let files = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(Error::io("Read region directory", &folder, e)),
    };
    let mut full = 0;
    for file in files {
        cancelled(stop)?;
        let path = file
            .map_err(|e| Error::io("Read region entry", &folder, e))?
            .path();
        match path.extension().and_then(|value| value.to_str()) {
            Some("mcc") => {
                sidecar(&path, area)?;
                continue;
            }
            Some("mca") => (),
            _ => continue,
        }
        let key = RegionPos::parse(&path).map_err(|e| Error::save(&path, e))?;
        let rows = area.rows(key);
        if rows == [0; 32] {
            continue;
        }
        let mut region = open(&path)?.ok_or_else(|| Error::Changed(path.clone()))?;
        let terrain = if store == Store::Terrain {
            None
        } else {
            open(&root.join(Store::Terrain.directory()).join(key.file_name()))?
        };
        for (z, mut row) in (key.z() * 32..).zip(rows) {
            while row != 0 {
                cancelled(stop)?;
                let pos = ChunkPos::new(key.x() * 32 + row.trailing_zeros().cast_signed(), z);
                row &= row - 1;
                match super::read_slot(&mut region, &path, pos, store, dimension)? {
                    Status::Absent => (),
                    Status::Partial(status) => return Err(Error::Partial { path, pos, status }),
                    Status::Full if store == Store::Terrain => full += 1,
                    Status::Full => {
                        let Some(terrain) = &terrain else {
                            return Err(orphan(&path, pos));
                        };
                        if terrain
                            .entry(pos)
                            .map_err(|e| Error::save(&path, e))?
                            .is_none()
                        {
                            return Err(orphan(&path, pos));
                        }
                    }
                }
            }
        }
    }
    Ok(full)
}

fn sidecar_name(pos: ChunkPos) -> String {
    format!("c.{}.{}.mcc", pos.x, pos.z)
}

pub(crate) fn parse_sidecar(path: &Path) -> Result<ChunkPos, Error> {
    let invalid = || Error::unsupported(path, "Expected a canonical c.<x>.<z>.mcc sidecar");
    let (x, z) = path
        .file_stem()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("c."))
        .and_then(|n| n.split_once('.'))
        .ok_or_else(invalid)?;
    let pos = ChunkPos::new(
        x.parse().map_err(|_| invalid())?,
        z.parse().map_err(|_| invalid())?,
    );
    if path.file_name().and_then(|n| n.to_str()) != Some(sidecar_name(pos).as_str()) {
        return Err(invalid());
    }
    Ok(pos)
}

fn sidecar(path: &Path, area: &Selection) -> Result<(), Error> {
    let pos = parse_sidecar(path)?;
    if area.contains(pos) {
        let file = open(&path.with_file_name(pos.region().file_name()))?;
        validate_sidecar(path, file.as_ref(), pos)?;
    }
    Ok(())
}

fn validate_sidecar(path: &Path, file: Option<&Region>, pos: ChunkPos) -> Result<(), Error> {
    lock::check_file(path, false)?;
    let entry = file
        .map(|region| region.entry(pos))
        .transpose()
        .map_err(|e| Error::save(path, e))?
        .flatten();
    if !entry.is_some_and(|e| e.external) {
        return Err(Error::unsupported(
            path,
            "Sidecar has no matching external record",
        ));
    }
    Ok(())
}

pub(crate) fn read(
    region: &mut Region,
    path: &Path,
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
) -> Result<Status, Error> {
    slot_info(region, path, pos, store, dimension).map(|(status, _)| status)
}

pub(crate) fn slot_info(
    region: &mut Region,
    path: &Path,
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
) -> Result<(Status, Option<u64>), Error> {
    let Some(bytes) = region
        .read(pos, Limits::default())
        .map_err(|e| Error::save(path, e))?
    else {
        return Ok((Status::Absent, None));
    };
    record_info(&bytes, path, pos, store, dimension, false)
}

pub(crate) fn record_info(
    bytes: &[u8],
    path: &Path,
    pos: ChunkPos,
    store: Store,
    dimension: Dimension,
    generated: bool,
) -> Result<(Status, Option<u64>), Error> {
    let error = |source| Error::Record {
        path: path.to_owned(),
        pos,
        source,
    };
    let mut document = crabgen_nbt::decode(bytes, crabgen_nbt::Limits::default())
        .map_err(|e| error(RecordError::Nbt(e)))?;
    let status = match save::record::validate(&document, pos, store, dimension) {
        Ok(()) => Status::Full,
        Err(RecordError::Incomplete(status)) if known(&status) => Status::Partial(status),
        Err(source) => return Err(error(source)),
    };
    if generated && matches!(status, Status::Partial(_)) {
        // Generator output includes all sections even at the terrain stage.
        // Validate the complete palettes without changing the caller's bytes.
        document
            .root
            .insert("status".into(), Tag::String("minecraft:full".into()));
        save::record::validate(&document, pos, store, dimension).map_err(error)?;
    }
    match store {
        Store::Terrain => compatible(path, pos, &document.root)?,
        Store::Entities => ancillary::entities(&document.root).map_err(error)?,
        Store::Poi => ancillary::points(&document.root, pos, dimension).map_err(error)?,
    }
    let inhabited = match document.root.get("InhabitedTime") {
        Some(Tag::Long(ticks)) => u64::try_from(*ticks).ok(),
        _ => None,
    };
    Ok((status, inhabited))
}

fn known(status: &str) -> bool {
    matches!(
        status,
        "minecraft:empty"
            | "minecraft:structure_starts"
            | "minecraft:structure_references"
            | "minecraft:biomes"
            | "minecraft:noise_biomes"
            | "minecraft:terrain"
            | "minecraft:features"
            | "minecraft:initialize_light"
            | "minecraft:light"
            | "minecraft:spawn"
    )
}

fn compatible(path: &Path, pos: ChunkPos, root: &Compound) -> Result<(), Error> {
    let reject = |field: &str| {
        Error::unsupported(
            path,
            format!(
                "Chunk ({}, {}) has unsupported {field}. Upgrades and custom data require separate handling",
                pos.x, pos.z
            ),
        )
    };
    for field in [
        "blending_data",
        "below_zero_retrogen",
        "upgrade_data",
        "UpgradeData",
        "Level",
        "Status",
    ] {
        if root.contains_key(field) {
            return Err(reject(field));
        }
    }
    if let Some(sections) = root.get("sections").and_then(Tag::as_list) {
        for section in sections.iter().filter_map(Tag::as_compound) {
            for key in ["block_states", "biomes"] {
                if let Some(palette) = section
                    .get(key)
                    .and_then(Tag::as_compound)
                    .and_then(|fields| fields.get("palette"))
                    .and_then(Tag::as_list)
                {
                    for state in palette {
                        let name = state
                            .as_str()
                            .or_else(|| {
                                let fields = state.as_compound()?;
                                fields.get("id").or_else(|| fields.get(""))?.as_str()
                            })
                            .ok_or_else(|| reject(key))?;
                        if !name.starts_with("minecraft:") {
                            return Err(reject(name));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
