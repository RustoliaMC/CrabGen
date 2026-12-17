//! Validate all existing records. Only changed slots need candidate parsing
//! or baseline comparison. Keep one decoded store payload in memory at a time.
use super::{
    Addition, BTreeMap, Cancellation, Dimension, Error, Files, Key, Masks, Plan, Record, RegionPos,
    STORES, Scope, Session, Store, files, payload, position, session,
};
use crate::{
    WORLD_LIMIT,
    save::{journal, maintenance},
};
use crabgen_anvil::{Limits, Region};
use session::Status;
use sha2::{Digest, Sha256};
use std::path::Path;

fn index<'a>(
    records: impl IntoIterator<Item = &'a Record>,
    region: &mut Option<RegionPos>,
    stop: &Cancellation,
) -> Result<BTreeMap<usize, &'a Record>, Error> {
    let mut result = BTreeMap::new();
    for record in records {
        files::cancelled(Some(stop))?;
        let pos = position(record);
        if [pos.x, pos.z]
            .into_iter()
            .any(|n| !(-WORLD_LIMIT..WORLD_LIMIT).contains(&(i64::from(n) * 16)))
            || *region.get_or_insert(pos.region()) != pos.region()
            || result.insert(pos.slot(), record).is_some()
        {
            return Err(Error::Target(pos));
        }
    }
    Ok(result)
}

pub(super) fn plan<'a, 'b>(
    session: &Session,
    dimension: Dimension,
    records: impl IntoIterator<Item = &'a Record>,
    baselines: impl IntoIterator<Item = &'b Record>,
    timestamp: u32,
    stop: &Cancellation,
) -> Result<Plan<'a>, Error> {
    session.revalidate()?;
    let root = session.root();
    if maintenance::pending(root).map_err(|_| Error::Invalid(root.to_owned()))? {
        return Err(Error::Pending(root.to_owned()));
    }
    let mut region = None;
    let mut records = index(records, &mut region, stop)?;
    let region = region.ok_or(Error::Empty)?;
    let baselines = index(baselines, &mut Some(region), stop)?;
    let scope = Scope {
        dimension,
        region,
        removed: [0; 32],
    };
    let mut statuses = vec![Status::Absent; 1024];
    let base = inspect(root, scope, &mut statuses, stop)?;
    let mut sources = Sources::open(root, &scope, &base.before)?;
    let mut masks = Box::<Masks>::default();
    for (&slot, &candidate) in &records {
        files::cancelled(Some(stop))?;
        let baseline = baselines.get(&slot).copied();
        let rows = classify(
            &mut masks,
            &statuses[slot],
            &mut sources,
            root,
            &scope,
            candidate,
            baseline,
        )?;
        rows[slot / 32] |= 1 << (slot % 32);
    }
    records.retain(|&slot, _| masks.changed(slot));
    let mut hash = Sha256::new();
    hash.update(b"CrabGen append 1\0");
    hash.update(base.token());
    hash.update(timestamp.to_be_bytes());
    for rows in masks.rows() {
        for row in rows {
            hash.update(row.to_be_bytes());
        }
    }
    for record in records.values() {
        files::cancelled(Some(stop))?;
        for store in STORES {
            let bytes = payload(record, store);
            hash.update([u8::from(bytes.is_some())]);
            if let Some(bytes) = bytes {
                hash.update(Sha256::digest(bytes));
            }
        }
    }
    let addition = Addition {
        token: hash.finalize().into(),
        masks,
    };
    session.revalidate()?;
    Ok(Plan {
        base,
        addition,
        records,
        timestamp,
    })
}

fn inspect(
    root: &Path,
    scope: Scope,
    statuses: &mut [Status],
    stop: &Cancellation,
) -> Result<journal::Plan, Error> {
    let world = files::world(root, scope.dimension)?;
    let before = files::inventory(root, &scope, Some(stop), files::View::Preview)?;
    if before.is_empty() {
        return Ok(journal::Plan {
            scope,
            summary: journal::Summary::default(),
            world,
            before,
        });
    }
    journal::Plan::evaluate(root, scope, world, before, Some(stop), |pos, status, _| {
        statuses[pos.slot()] = status.clone();
        false
    })
}

struct Sources(Vec<(Store, Option<Region>)>);

impl Sources {
    fn open(root: &Path, scope: &Scope, before: &Files) -> Result<Self, Error> {
        let mut sources = Vec::new();
        for store in STORES {
            let key = Key::primary(store);
            let region = if before.contains_key(&key) {
                Some(Region::open(key.path(root, scope))?)
            } else {
                None
            };
            sources.push((store, region));
        }
        Ok(Self(sources))
    }

    fn matches(&mut self, candidate: &Record) -> Result<bool, Error> {
        for (store, file) in &mut self.0 {
            let bytes = if let Some(region) = file {
                region.read(position(candidate), Limits::default())?
            } else {
                None
            };
            if bytes.as_deref() != payload(candidate, *store) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn rank(status: &Status) -> Option<u8> {
    match status {
        Status::Absent => Some(0),
        Status::Partial(stage) if stage == "minecraft:structure_starts" => Some(1),
        Status::Partial(stage) if stage == "minecraft:noise_biomes" => Some(2),
        Status::Partial(stage) if stage == "minecraft:terrain" => Some(3),
        Status::Partial(stage) if stage == "minecraft:initialize_light" => Some(4),
        Status::Partial(_) => None,
        Status::Full => Some(5),
    }
}

fn classify<'m>(
    masks: &'m mut Masks,
    status: &Status,
    sources: &mut Sources,
    root: &Path,
    scope: &Scope,
    candidate: &Record,
    baseline: Option<&Record>,
) -> Result<&'m mut [u32; 32], Error> {
    let pos = position(candidate);
    match status {
        Status::Full => return Ok(&mut masks.skipped_full),
        Status::Partial(_) if sources.matches(candidate)? => {
            return Ok(&mut masks.unchanged_partial);
        }
        Status::Partial(_) => {
            let baseline = baseline.ok_or(Error::Baseline(pos))?;
            if !sources.matches(baseline)? {
                return Err(Error::Baseline(pos));
            }
        }
        Status::Absent => {}
    }
    let mut next = Status::Absent;
    for store in STORES {
        let Some(bytes) = payload(candidate, store) else {
            continue;
        };
        let path = Key::primary(store).path(root, scope);
        let (stage, _) = session::record_info(bytes, &path, pos, store, scope.dimension, true)?;
        if store == Store::Terrain {
            next = stage;
        }
    }
    if rank(&next).ok_or(Error::Stage(pos))? <= rank(status).ok_or(Error::Stage(pos))? {
        return Err(Error::Stage(pos));
    }
    Ok(if *status == Status::Absent {
        &mut masks.inserted
    } else {
        &mut masks.promoted
    })
}
