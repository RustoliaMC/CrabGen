//! Structural checks for optional stores. Preserve unrelated gameplay fields.
use super::{ChunkPos, Compound, Dimension, RecordError, Tag};
use crate::profile::JAVA_26_4;

fn list<'a>(fields: &'a Compound, key: &'static str) -> Result<&'a [Tag], RecordError> {
    fields
        .get(key)
        .and_then(Tag::as_list)
        .ok_or(RecordError::Field(key))
}

pub(super) fn entities(root: &Compound) -> Result<(), RecordError> {
    for item in list(root, "Entities")? {
        let entity = item.as_compound().ok_or(RecordError::Field("Entities[]"))?;
        if entity
            .get("id")
            .and_then(Tag::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(RecordError::Field("Entities[].id"));
        }
        if !matches!(entity.get("UUID"),Some(Tag::IntArray(words)) if words.len()==4) {
            return Err(RecordError::Field("Entities[].UUID"));
        }
        // Position in the root identifies the store slot. This checks the
        // individual coordinates without trying to replay moving entities.
        let point = list(entity, "Pos")?;
        if point.len() != 3
            || !point
                .iter()
                .all(|v| matches!(v,Tag::Double(n) if n.is_finite()))
        {
            return Err(RecordError::Field("Entities[].Pos"));
        }
    }
    Ok(())
}

pub(super) fn points(
    root: &Compound,
    pos: ChunkPos,
    dimension: Dimension,
) -> Result<(), RecordError> {
    let sections = root
        .get("Sections")
        .and_then(Tag::as_compound)
        .ok_or(RecordError::Field("Sections"))?;
    for (key, value) in sections {
        let section = key
            .parse::<i8>()
            .ok()
            .filter(|y| JAVA_26_4.sections(dimension).contains(y) && y.to_string() == *key)
            .ok_or(RecordError::Field("Sections key"))?;
        let fields = value
            .as_compound()
            .ok_or(RecordError::Field("Sections[]"))?;
        // Stock PoiSection.Packed defaults a missing Valid to false.
        if !matches!(fields.get("Valid"), None | Some(Tag::Byte(0 | 1))) {
            return Err(RecordError::Field("Sections[].Valid"));
        }
        for item in list(fields, "Records")? {
            let point = item.as_compound().ok_or(RecordError::Field("Records[]"))?;
            if point
                .get("type")
                .and_then(Tag::as_str)
                .is_none_or(str::is_empty)
            {
                return Err(RecordError::Field("Records[].type"));
            }
            if !matches!(point.get("free_tickets"), None | Some(Tag::Int(0..))) {
                return Err(RecordError::Field("Records[].free_tickets"));
            }
            let Some(Tag::IntArray(coords)) = point.get("pos") else {
                return Err(RecordError::Field("Records[].pos"));
            };
            let [x, y, z] = coords.as_slice() else {
                return Err(RecordError::Field("Records[].pos"));
            };
            if x.div_euclid(16) != pos.x
                || y.div_euclid(16) != i32::from(section)
                || z.div_euclid(16) != pos.z
            {
                return Err(RecordError::Position);
            }
        }
    }
    Ok(())
}
