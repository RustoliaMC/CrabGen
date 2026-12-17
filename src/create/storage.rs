//! Exclusive reservation, bounded region assembly and publication of fresh files.

use super::{Cancellation, Dimension, Error, Path, PathBuf, Trial, check, decorated, io, save};
use crabgen_anvil::{ChunkPos, Compression, Region, RegionWriter};
use crabgen_nbt::{Limits, encode_gzip};
use save::Store;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
};

fn at(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn create(path: &Path, payload: &[u8]) -> Result<(), Error> {
    let mut file = File::create_new(path).map_err(at(path))?;
    file.write_all(payload)
        .and_then(|()| file.sync_all())
        .map_err(at(path))
}

fn link(from: &Path, to: &Path) -> Result<(), Error> {
    fs::hard_link(from, to).map_err(at(to))
}

// Exclusive directory creation is the lock. A second creator loses even
// while this process is preparing inputs, before level.dat exists.
pub(super) fn reserve<T>(
    world: &Path,
    trial: &Trial,
    execute: impl FnOnce(&Path) -> Result<T, Error>,
) -> Result<T, Error> {
    fs::create_dir(world).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            Error::Exists(world.to_owned())
        } else {
            at(world)(e)
        }
    })?;
    let result = prepare(world, trial, execute);
    if result.is_err() {
        // Only remove an empty reservation. Never recursively remove a
        // destination or delete files another program might have added.
        let _ = fs::remove_dir(world);
    }
    result
}

fn prepare<T>(
    world: &Path,
    trial: &Trial,
    execute: impl FnOnce(&Path) -> Result<T, Error>,
) -> Result<T, Error> {
    let temp = tempfile::Builder::new()
        .prefix(".crabgen-")
        .tempdir_in(world)
        .map_err(at(world))?;
    let stage = temp.path();
    let manifest = stage.join("request.txt");
    let request = format!(
        "26.4\nseed={}\npreset={}\nstructures={}\nx={:?}\nz={:?}\n",
        trial.seed,
        trial.preset,
        trial.structures,
        trial.plan.x(),
        trial.plan.z()
    );
    create(&manifest, request.as_bytes())?;
    // Check hard link support before expensive generation.
    link(&manifest, &stage.join("link-test"))?;
    execute(stage)
}

#[derive(Debug)]
struct Group<'a> {
    dimension: Dimension,
    store: Store,
    payloads: Vec<(ChunkPos, &'a [u8])>,
}

#[derive(Debug)]
pub(super) struct Files<'a> {
    groups: BTreeMap<PathBuf, Group<'a>>,
    sidecars: Vec<PathBuf>,
}

pub(super) fn write<'a>(
    stage: &Path,
    reports: impl IntoIterator<Item = (Dimension, &'a decorated::Report)>,
    metadata: &save::Metadata,
    stop: &Cancellation,
) -> Result<Files<'a>, Error> {
    let mut groups = BTreeMap::new();
    for (dimension, report) in reports {
        let root = Path::new(dimension.directory());
        for record in report.records.iter().chain(&report.support) {
            let [x, z] = record.position;
            let pos = ChunkPos::new(x, z);
            for (store, data) in [
                (Store::Terrain, Some(record.terrain.as_slice())),
                (Store::Entities, record.entities.as_deref()),
                (Store::Poi, record.points.as_deref()),
            ] {
                if let Some(bytes) = data {
                    let path = root.join(store.directory()).join(pos.region().file_name());
                    groups
                        .entry(path)
                        .or_insert_with(|| Group {
                            dimension,
                            store,
                            payloads: Vec::new(),
                        })
                        .payloads
                        .push((pos, bytes));
                }
            }
        }
    }
    for (relative, group) in &groups {
        let path = stage.join(relative);
        let parent = stage
            .join(group.dimension.directory())
            .join(group.store.directory());
        fs::create_dir_all(&parent).map_err(at(&parent))?;
        let mut writer = RegionWriter::create(path)?;
        for &(pos, bytes) in &group.payloads {
            check(stop)?;
            writer.write(pos, 0, Compression::Zlib, bytes)?;
        }
        writer.finish()?;
    }
    let folder = stage.join("data/minecraft");
    fs::create_dir_all(&folder).map_err(at(&folder))?;
    for (path, doc) in [
        (save::GENERATION, &metadata.generation),
        (save::LEVEL, &metadata.level),
    ] {
        create(&stage.join(path), &encode_gzip(doc, Limits::default())?)?;
    }
    Ok(Files {
        groups,
        sidecars: Vec::new(),
    })
}

impl Files<'_> {
    pub(super) fn compare(&mut self, stage: &Path, stop: &Cancellation) -> Result<(), Error> {
        for (relative, group) in &self.groups {
            let mut file = Region::open(stage.join(relative))?;
            for &(pos, expected) in &group.payloads {
                check(stop)?;
                let actual = file.read(pos, crabgen_anvil::Limits::default())?;
                if actual.as_deref() != Some(expected) {
                    return Err(Error::Mismatch {
                        store: group.store,
                        position: [pos.x, pos.z],
                    });
                }
                if file.entry(pos)?.is_some_and(|entry| entry.external) {
                    self.sidecars
                        .push(relative.with_file_name(format!("c.{}.{}.mcc", pos.x, pos.z)));
                }
            }
        }
        Ok(())
    }

    pub(super) fn publish(self, stage: &Path, world: &Path) -> Result<(), Error> {
        // Create every destination component exclusively. No replace-style
        // rename, no recursive copying and no cancellation past this boundary.
        for dir in [
            "data",
            "data/minecraft",
            "dimensions",
            "dimensions/minecraft",
        ] {
            let path = world.join(dir);
            fs::create_dir(&path).map_err(at(&path))?;
        }
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let root = world.join(dimension.directory());
            if !self
                .groups
                .values()
                .any(|group| group.dimension == dimension)
            {
                continue;
            }
            fs::create_dir(&root).map_err(at(&root))?;
            for store in [Store::Terrain, Store::Entities, Store::Poi] {
                if self
                    .groups
                    .values()
                    .any(|group| group.dimension == dimension && group.store == store)
                {
                    let path = root.join(store.directory());
                    fs::create_dir(&path).map_err(at(&path))?;
                }
            }
        }
        for path in self.sidecars.iter().chain(self.groups.keys()) {
            link(&stage.join(path), &world.join(path))?;
        }
        for path in [save::GENERATION, save::LEVEL] {
            link(&stage.join(path), &world.join(path))?;
        }
        Ok(())
    }
}
