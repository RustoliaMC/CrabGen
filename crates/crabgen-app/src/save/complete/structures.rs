//! Validate the fresh structure envelope and references. Keep nested piece
//! data and the provider's reference-array order intact.

use super::{Compound, Error, Tag, TagType, identifier};
use std::collections::BTreeSet;

pub(super) fn validate(at: [i32; 2], fields: &Compound) -> Result<(), Error> {
    let get = |key| fields.get(key).and_then(Tag::as_compound);
    let (Some(starts), Some(references)) = (get("starts"), get("References")) else {
        return Err(Error::Field("structures"));
    };
    if fields.len() != 2 {
        return Err(Error::Field("structures"));
    }
    for (id, start) in starts {
        if !identifier(id) || !start.as_compound().is_some_and(|s| valid_start(at, s)) {
            return Err(Error::Structure {
                field: "starts",
                id: id.clone(),
            });
        }
    }
    for (id, refs) in references {
        if !identifier(id) || !matches!(refs, Tag::LongArray(values) if valid_refs(at, values)) {
            return Err(Error::Structure {
                field: "References",
                id: id.clone(),
            });
        }
    }
    Ok(())
}

fn valid_start([x, z]: [i32; 2], start: &Compound) -> bool {
    let integer = |key| start.get(key).and_then(Tag::as_int);
    integer("ChunkX") == Some(x)
        && integer("ChunkZ") == Some(z)
        && integer("references").is_some_and(|n| n >= 0)
        && matches!(start.get("Children"), Some(Tag::List(TagType::Compound, pieces))
            if !pieces.is_empty() && pieces.iter().all(|p| p.as_compound().is_some()))
}

fn valid_refs([x, z]: [i32; 2], refs: &[i64]) -> bool {
    let mut seen = BTreeSet::new();
    !refs.is_empty()
        && refs.iter().all(|value| {
            // Java packs the owner chunk's X in the low half and Z in the high half.
            let [x0, x1, x2, x3, z0, z1, z2, z3] = value.to_le_bytes();
            x.abs_diff(i32::from_le_bytes([x0, x1, x2, x3])) <= 8
                && z.abs_diff(i32::from_le_bytes([z0, z1, z2, z3])) <= 8
                && seen.insert(*value)
        })
}
