//! Versioned, bounded journal encoding. No path or deletion command is
//! accepted from disk. Only keys derived from a single region are valid.
use super::append::{Addition, Masks};
use super::{Dimension, Files, Key, Plan, Receipt, RegionPos, Scope, Summary, files::Stamp};
use sha2::{Digest, Sha256};

pub(super) const MAGIC: &[u8; 8] = b"CGWORLD1";
// Two inventories of at most 3 * 1025 files plus a small fixed header.
pub(super) const MAX_BYTES: u64 = 1024 + 2 * Key::COUNT as u64 * 58;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Ledger {
    pub id: [u8; 16],
    pub plan: Plan,
    pub addition: Option<Addition>,
    // No region can be published before this is recorded durably.
    pub after: Option<Files>,
}

impl Ledger {
    pub(super) fn receipt(&self) -> Receipt {
        let scope = &self.plan.scope;
        let mut summary = self.plan.summary;
        if self.addition.is_some()
            && let Some(after) = &self.after
        {
            summary.after_bytes = after.values().map(|s| s.len).sum();
        }
        Receipt {
            id: self.id,
            token: self
                .addition
                .as_ref()
                .map_or_else(|| self.plan.token(), |a| a.token),
            dimension: scope.dimension,
            region: scope.region,
            operation: if self.addition.is_some() {
                super::Operation::Append
            } else {
                scope.operation()
            },
            removed: Box::new(scope.removed),
            appended: self.addition.as_ref().map(|a| a.masks.clone()),
            summary,
        }
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = encode_plan(&self.plan);
        bytes.extend_from_slice(&self.id);
        if let Some(addition) = &self.addition {
            bytes[MAGIC.len()] |= 0x80;
            bytes.extend_from_slice(&addition.token);
            for rows in addition.masks.rows() {
                for row in rows {
                    bytes.extend_from_slice(&row.to_be_bytes());
                }
            }
        }
        if let Some(after) = &self.after {
            put_files(&mut bytes, after);
        }
        let digest = Sha256::digest(&bytes);
        bytes.extend_from_slice(&digest);
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (mut input, checksum) = bytes.split_last_chunk::<32>()?;
        if Sha256::digest(input).as_slice() != checksum || take::<8>(&mut input)? != *MAGIC {
            return None;
        }
        let [flags] = take(&mut input)?;
        let dimension = match flags & 0x7f {
            0 => Dimension::Overworld,
            1 => Dimension::Nether,
            2 => Dimension::End,
            _ => return None,
        };
        let region = RegionPos::new(
            i32::from_be_bytes(take(&mut input)?),
            i32::from_be_bytes(take(&mut input)?),
        )?;
        let mut removed = [0; 32];
        for row in &mut removed {
            *row = u32::from_be_bytes(take(&mut input)?);
        }
        let scope = Scope {
            dimension,
            region,
            removed,
        };
        let world = take(&mut input)?;
        let summary = read_summary(&mut input)?;
        let before = read_files(&mut input)?;
        let plan = Plan {
            scope,
            summary,
            world,
            before,
        };
        let id = take(&mut input)?;
        let addition = if flags & 0x80 != 0 {
            let token = take(&mut input)?;
            let mut masks = Box::<Masks>::default();
            for rows in [
                &mut masks.inserted,
                &mut masks.promoted,
                &mut masks.skipped_full,
                &mut masks.unchanged_partial,
            ] {
                for row in rows {
                    *row = u32::from_be_bytes(take(&mut input)?);
                }
            }
            Some(Addition { token, masks })
        } else {
            None
        };
        let after = if input.is_empty() {
            None
        } else {
            Some(read_files(&mut input)?)
        };
        let ledger = Self {
            id,
            plan,
            addition,
            after,
        };
        (input.is_empty() && ledger.valid()).then_some(ledger)
    }

    fn valid_append(&self, addition: &Addition) -> bool {
        let before = &self.plan.before;
        if !addition.masks.valid()
            || self.plan.scope.removed != [0; 32]
            || self.plan.summary.deletions != 0
        {
            return false;
        }
        let Some(after) = &self.after else {
            return true;
        };
        if !after.contains_key(&Key::primary(super::Store::Terrain)) {
            return false;
        }
        for key in before.keys().chain(after.keys()) {
            if !after.contains_key(&Key::primary(key.store())) {
                return false;
            }
            if !key.main()
                && !addition.masks.changed(key.slot())
                && before.get(key) != after.get(key)
            {
                return false;
            }
        }
        true
    }

    fn valid(&self) -> bool {
        let Plan {
            summary,
            scope,
            before,
            ..
        } = &self.plan;
        if summary.regions > 3
            || (summary.regions == 0 && self.addition.is_none())
            || summary.sidecars > 3072
            || summary.records > 3072
            || summary.chunks > 1024
            || summary.chunks > summary.records
            || summary.sidecars > summary.records
            || summary.removed_chunks > summary.chunks
            || summary.removed_chunks > summary.deletions
            || summary.deletions > summary.records
            || summary.removed_chunks != scope.removed.iter().map(|r| r.count_ones()).sum::<u32>()
            || summary.after_bytes > summary.before_bytes
            || before.len() as u64 != u64::from(summary.regions + summary.sidecars)
            || before.keys().filter(|k| k.main()).count() as u64 != u64::from(summary.regions)
            || before.values().map(|s| s.len).sum::<u64>() != summary.before_bytes
        {
            return false;
        }
        if let Some(addition) = &self.addition {
            return self.valid_append(addition);
        }
        let Some(after) = &self.after else {
            return true;
        };
        if after.values().map(|s| s.len).sum::<u64>() != summary.after_bytes
            || after.keys().any(|key| !before.contains_key(key))
        {
            return false;
        }
        before.iter().all(|(key, stamp)| {
            if key.main() {
                after.get(key).is_some_and(|new| new.len <= stamp.len)
            } else if key.deleted(scope) {
                !after.contains_key(key)
            } else {
                after.get(key) == Some(stamp)
            }
        })
    }
}

pub(super) fn token(plan: &Plan) -> [u8; 32] {
    Sha256::digest(encode_plan(plan)).into()
}

fn encode_plan(plan: &Plan) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    bytes.push(match plan.scope.dimension {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::End => 2,
    });
    bytes.extend_from_slice(&plan.scope.region.x().to_be_bytes());
    bytes.extend_from_slice(&plan.scope.region.z().to_be_bytes());
    for row in plan.scope.removed {
        bytes.extend_from_slice(&row.to_be_bytes());
    }
    bytes.extend_from_slice(&plan.world);
    let summary = plan.summary;
    for value in [
        summary.regions,
        summary.sidecars,
        summary.chunks,
        summary.records,
        summary.removed_chunks,
        summary.deletions,
    ] {
        bytes.extend_from_slice(&value.to_be_bytes());
    }
    bytes.extend_from_slice(&summary.before_bytes.to_be_bytes());
    bytes.extend_from_slice(&summary.after_bytes.to_be_bytes());
    put_files(&mut bytes, &plan.before);
    bytes
}

fn put_files(bytes: &mut Vec<u8>, files: &Files) {
    bytes.extend_from_slice(&(files.len() as u64).to_be_bytes());
    for (key, stamp) in files {
        bytes.extend_from_slice(&key.id().to_be_bytes());
        for word in stamp.identity {
            bytes.extend_from_slice(&word.to_be_bytes());
        }
        bytes.extend_from_slice(&stamp.len.to_be_bytes());
        bytes.extend_from_slice(&stamp.hash);
    }
}

fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = input.split_first_chunk::<N>()?;
    *input = rest;
    Some(*head)
}

fn read_summary(input: &mut &[u8]) -> Option<Summary> {
    Some(Summary {
        regions: u32::from_be_bytes(take(input)?),
        sidecars: u32::from_be_bytes(take(input)?),
        chunks: u32::from_be_bytes(take(input)?),
        records: u32::from_be_bytes(take(input)?),
        removed_chunks: u32::from_be_bytes(take(input)?),
        deletions: u32::from_be_bytes(take(input)?),
        before_bytes: u64::from_be_bytes(take(input)?),
        after_bytes: u64::from_be_bytes(take(input)?),
    })
}

fn read_files(input: &mut &[u8]) -> Option<Files> {
    let count = u64::from_be_bytes(take(input)?);
    if count > u64::from(Key::COUNT) {
        return None;
    }
    let mut files = Files::new();
    for _ in 0..count {
        let key = Key::new(u16::from_be_bytes(take(input)?))?;
        let identity = [
            u64::from_be_bytes(take(input)?),
            u64::from_be_bytes(take(input)?),
        ];
        let len = u64::from_be_bytes(take(input)?);
        if len == 0
            || len > key.limit()
            || (key.main() && (len < 8192 || len % 4096 != 0))
            || files.last_key_value().is_some_and(|(&id, _)| id >= key)
        {
            return None;
        }
        files.insert(
            key,
            Stamp {
                identity,
                len,
                hash: take(input)?,
            },
        );
    }
    Some(files)
}
