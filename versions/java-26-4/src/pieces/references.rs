//! Horizontal start intersections and 26.4 reference array order.

use super::{Bounds, Compound, Error, Generated, Tag};
use std::collections::BTreeMap;

/// Build the target chunk's `structures` compound from generated starts.
///
/// Supply this chunk's starts and those in its eight-chunk square halo for
/// a single world. Input order is immaterial. References include the owner
/// when its start box overlaps its own chunk. The caller is responsible
/// for supplying every required neighbor before invoking this function.
///
/// # Errors
///
/// Rejects an out-of-world target or multiple local starts of one type.
pub fn structures(chunk: [i32; 2], neighboring: &[Generated]) -> Result<Compound, Error> {
    if chunk
        .into_iter()
        .any(|v| !(-1_875_000..1_875_000).contains(&v))
    {
        return Err(Error::Chunk(chunk));
    }
    let mut starts = Compound::new();
    let mut grouped = BTreeMap::<&str, Vec<[i32; 2]>>::new();
    for start in neighboring {
        if start.chunk == chunk
            && starts
                .insert(start.structure.clone(), Tag::Compound(start.tag()))
                .is_some()
        {
            return Err(Error::Duplicate(start.structure.clone()));
        }
        if start.chunk[0].abs_diff(chunk[0]) <= 8
            && start.chunk[1].abs_diff(chunk[1]) <= 8
            && intersects(chunk, start.bounds)
        {
            grouped
                .entry(&start.structure)
                .or_default()
                .push(start.chunk);
        }
    }
    let mut references = Compound::new();
    for (id, mut sources) in grouped {
        // ChunkGenerator scans X in the outer loop and Z in the inner loop.
        sources.sort_unstable();
        sources.dedup();
        references.insert(id.to_owned(), Tag::LongArray(ordered(&sources)));
    }
    Ok(Compound::from([
        ("starts".into(), Tag::Compound(starts)),
        ("References".into(), Tag::Compound(references)),
    ]))
}

pub(crate) fn linked<'a>(at: [i32; 2], starts: &'a [Generated], id: &str) -> Vec<&'a Generated> {
    let mut hits = starts.iter().filter(|s| {
        s.structure == id
            && s.chunk[0].abs_diff(at[0]) <= 8
            && s.chunk[1].abs_diff(at[1]) <= 8
            && intersects(at, s.bounds)
    });
    let Some(first) = hits.next() else {
        return Vec::new();
    };
    let Some(second) = hits.next() else {
        return vec![first];
    };
    let mut members = BTreeMap::from([(pack(first.chunk), first), (pack(second.chunk), second)]);
    members.extend(hits.map(|s| (pack(s.chunk), s)));
    let mut owners = members.values().map(|s| s.chunk).collect::<Vec<_>>();
    owners.sort_unstable();
    ordered(&owners)
        .into_iter()
        .map(|packed| members[&packed])
        .collect()
}

fn intersects([cx, cz]: [i32; 2], bounds: Bounds) -> bool {
    let (x, z) = (cx * 16, cz * 16);
    bounds.max[0] >= x && bounds.min[0] <= x + 15 && bounds.max[2] >= z && bounds.min[2] <= z + 15
}

fn pack([x, z]: [i32; 2]) -> i64 {
    (i64::from(z) << 32) | i64::from(x.cast_unsigned())
}

// Match LongOpenHashSet.toLongArray. New chunk reference sets start with
// 32 slots. Zero is stored separately and visited first, followed by the
// occupied slots in descending order. Rehash visits the old slots in the
// same order. The eight-chunk halo permits at most 289 distinct sources.
fn ordered(sources: &[[i32; 2]]) -> Vec<i64> {
    if let [source] = sources {
        return vec![pack(*source)];
    }
    let mut slots = vec![0; 32];
    let mut zero = false;
    for (i, &source) in sources.iter().enumerate() {
        let value = pack(source);
        if value == 0 {
            zero = true;
        } else {
            insert(&mut slots, value);
        }
        if i + 1 > slots.len() * 3 / 4 {
            let mut larger = vec![0; slots.len() * 2];
            for &old in slots.iter().rev().filter(|&&v| v != 0) {
                insert(&mut larger, old);
            }
            slots = larger;
        }
    }
    let mut values = Vec::with_capacity(sources.len());
    if zero {
        values.push(0);
    }
    values.extend(slots.into_iter().rev().filter(|&v| v != 0));
    values
}

fn insert(slots: &mut [i64], value: i64) {
    let product = value.cast_unsigned().wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let hash = product ^ (product >> 32);
    let bytes = (hash ^ (hash >> 16)).to_le_bytes();
    // Only the low nine bits can be addressed within a single halo.
    let mask = slots.len() - 1;
    let mut index = usize::from(u16::from_le_bytes([bytes[0], bytes[1]])) & mask;
    while slots[index] != 0 {
        index = (index + 1) & mask;
    }
    slots[index] = value;
}
