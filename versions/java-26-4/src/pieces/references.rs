//! Horizontal start intersections and 26.4 reference array order.

use super::{Compound, Error, Generated, Tag};
use crabgen_worldgen::placement::{intersects, pack, references};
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
            && intersects(chunk, start.bounds.min, start.bounds.max)
        {
            grouped
                .entry(&start.structure)
                .or_default()
                .push(start.chunk);
        }
    }
    let mut links = Compound::new();
    for (id, sources) in grouped {
        links.insert(id.to_owned(), Tag::LongArray(references(chunk, sources)));
    }
    Ok(Compound::from([
        ("starts".into(), Tag::Compound(starts)),
        ("References".into(), Tag::Compound(links)),
    ]))
}

pub(crate) fn linked<'a>(at: [i32; 2], starts: &'a [Generated], id: &str) -> Vec<&'a Generated> {
    let mut hits = starts.iter().filter(|s| {
        s.structure == id
            && s.chunk[0].abs_diff(at[0]) <= 8
            && s.chunk[1].abs_diff(at[1]) <= 8
            && intersects(at, s.bounds.min, s.bounds.max)
    });
    let Some(first) = hits.next() else {
        return Vec::new();
    };
    let Some(second) = hits.next() else {
        return vec![first];
    };
    let mut members = BTreeMap::from([(pack(first.chunk), first), (pack(second.chunk), second)]);
    members.extend(hits.map(|s| (pack(s.chunk), s)));
    references(at, members.values().map(|start| start.chunk))
        .into_iter()
        .map(|packed| members[&packed])
        .collect()
}
