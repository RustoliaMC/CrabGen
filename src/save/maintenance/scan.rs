//! Enumerate the files that exist. Never walk all chunks in a world-limit
//! selection. Only one physical group has decoded records in memory.
use super::{
    Cancellation, Dimension, Error, Group, Operation, Plan, Side, Store, Summary, io_error,
    journal, pending, session,
};
use crabgen_anvil::{ChunkPos, RegionPos};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

const MAX_FILES: usize = 1_048_576;
const MAX_GROUPS: usize = 262_144;
type Catalog = BTreeMap<(i32, i32), Vec<(Store, Option<ChunkPos>)>>;

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn catalog(root: &Path, dimension: Dimension, stop: &Cancellation) -> Result<Catalog, Error> {
    let mut result = Catalog::new();
    let mut count = 0;
    for store in [Store::Terrain, Store::Entities, Store::Poi] {
        let folder = root.join(dimension.directory()).join(store.directory());
        if !session::present(&folder, true)? {
            continue;
        }
        for entry in fs::read_dir(&folder).map_err(io_error(&folder))? {
            check(stop)?;
            let path = entry.map_err(io_error(&folder))?.path();
            let (region, pos) = match path.extension().and_then(|s| s.to_str()) {
                Some("mca") => (RegionPos::parse(&path)?, None),
                Some("mcc") => {
                    let pos = session::parse_sidecar(&path)?;
                    (pos.region(), Some(pos))
                }
                Some(s) if s.eq_ignore_ascii_case("mcc") || s.eq_ignore_ascii_case("mca") => {
                    return Err(Error::Invalid(path));
                }
                _ => continue,
            };
            session::check_file(&path, false)?;
            result
                .entry((region.z(), region.x()))
                .or_default()
                .push((store, pos));
            count += 1;
            if count > MAX_FILES || result.len() > MAX_GROUPS {
                return Err(Error::Capacity);
            }
        }
    }
    Ok(result)
}

fn digest(world: [u8; 32], dimension: Dimension, operation: Operation) -> Sha256 {
    let mut hash = Sha256::new();
    hash.update(b"CrabGen maintenance 1\0");
    hash.update(world);
    hash.update(dimension.directory().as_bytes());
    match operation {
        Operation::Compact => hash.update([0]),
        Operation::Trim {
            selection,
            side,
            max_inhabited_time,
        } => {
            hash.update([
                1,
                u8::from(side == Side::Inside),
                u8::from(max_inhabited_time.is_some()),
            ]);
            hash.update(max_inhabited_time.unwrap_or_default().to_be_bytes());
            for coordinate in selection.center() {
                hash.update(coordinate.to_be_bytes());
            }
            for width in selection.dimensions() {
                hash.update(width.to_be_bytes());
            }
            hash.update(Sha256::digest(selection.shape().name().as_bytes()));
        }
    }
    hash
}

fn selected(
    operation: Operation,
    summary: &mut Summary,
    pos: ChunkPos,
    status: &session::Status,
    inhabited: Option<u64>,
) -> bool {
    let partial = matches!(status, session::Status::Partial(_));
    let Operation::Trim {
        selection,
        side,
        max_inhabited_time,
    } = operation
    else {
        summary.partial += u64::from(partial);
        return true;
    };
    if selection.contains(pos) != (side == Side::Inside) {
        return false;
    }
    if partial {
        summary.partial += 1;
        return false;
    }
    match (max_inhabited_time, inhabited) {
        (None, _) => true,
        (Some(limit), Some(ticks)) => ticks <= limit,
        (Some(_), None) => {
            summary.unknown_time += 1;
            false
        }
    }
}

impl Summary {
    fn add(&mut self, group: journal::Summary) {
        self.groups += 1;
        self.files += u64::from(group.regions + group.sidecars);
        self.chunks += u64::from(group.chunks);
        self.records += u64::from(group.records);
        self.removed_chunks += u64::from(group.removed_chunks);
        self.deletions += u64::from(group.deletions);
        self.before_bytes += group.before_bytes;
        self.after_bytes += group.after_bytes;
    }
}

pub(super) fn preview(
    root: &Path,
    dimension: Dimension,
    operation: Operation,
    stop: &Cancellation,
) -> Result<Plan, Error> {
    check(stop)?;
    session::inspect(root)?;
    let root = fs::canonicalize(root).map_err(io_error(root))?;
    if pending(&root)? {
        return Err(Error::Pending(root));
    }
    let world = journal::world_id(&root, dimension)?;
    let mut hash = digest(world, dimension, operation);
    let mut groups = Vec::new();
    let mut summary = Summary::default();
    for ((z, x), entries) in catalog(&root, dimension, stop)? {
        check(stop)?;
        let region = RegionPos::new(x, z).ok_or_else(|| Error::Invalid(root.clone()))?;
        let mut rows = [0; 32];
        let compact = operation == Operation::Compact;
        let plan = journal::Plan::scan(
            &root,
            dimension,
            region,
            world,
            &entries,
            stop,
            |pos, status, inhabited| {
                let include = selected(operation, &mut summary, pos, status, inhabited);
                if include {
                    let slot = pos.slot();
                    rows[slot / 32] |= 1 << (slot % 32);
                }
                include && !compact
            },
        )
        .map_err(|err| match err {
            journal::Error::Cancelled => Error::Cancelled,
            other => Error::Journal(other),
        })?;
        let token = plan.token();
        // Even skipped groups are checked again before the first publication.
        hash.update(token);
        if !compact && rows == [0; 32] {
            continue;
        }
        let stores = entries
            .into_iter()
            .filter_map(|(store, pos)| pos.is_none().then_some(store))
            .collect();
        let group = plan.summary();
        summary.add(group);
        groups.push(Group {
            region,
            stores,
            rows,
            summary: group,
            token,
        });
    }
    check(stop)?;
    if journal::world_id(&root, dimension)? != world {
        return Err(Error::Approval);
    }
    Ok(Plan {
        dimension,
        operation,
        world,
        token: hash.finalize().into(),
        summary,
        groups,
    })
}
