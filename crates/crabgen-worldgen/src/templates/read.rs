//! Validate template-specific invariants after bounded NBT decoding.

use super::{Block, Entity, Error, Template};
use crabgen_data::blocks::{BlockRegistry, StateId};
use crabgen_nbt::{Compound, Tag, TagType};
use std::collections::BTreeSet;

pub(super) fn template(
    mut root: Compound,
    registry: &BlockRegistry,
    data_version: i32,
) -> Result<Template, Error> {
    if root.get("DataVersion").and_then(Tag::as_int) != Some(data_version) {
        return Err(Error::Field("DataVersion"));
    }
    let size = triple(&root, "size")?;
    if size.iter().any(|v| *v <= 0) {
        return Err(Error::Field("size"));
    }
    let palettes = match (root.get("palette"), root.get("palettes")) {
        (Some(single), None) => vec![palette(single, registry)?],
        (None, Some(list)) => list
            .as_list()
            .ok_or(Error::Field("palettes"))?
            .iter()
            .map(|item| palette(item, registry))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(Error::Field("palette")),
    };
    let width = palettes.first().ok_or(Error::Field("palettes"))?.len();
    if width == 0 || palettes.iter().any(|p| p.len() != width) {
        return Err(Error::Field("palette"));
    }
    let mut seen = BTreeSet::new();
    let mut blocks = Vec::new();
    for tag in take_list(&mut root, "blocks")? {
        let mut item = compound(tag, "blocks")?;
        let position = triple(&item, "pos")?;
        if position
            .into_iter()
            .zip(size)
            .any(|(v, n)| !(0..n).contains(&v))
            || !seen.insert(position)
        {
            return Err(Error::Position(position));
        }
        let index = item
            .get("state")
            .and_then(Tag::as_int)
            .ok_or(Error::Field("state"))?;
        let palette_index = usize::try_from(index)
            .ok()
            .filter(|&i| i < width)
            .ok_or(Error::PaletteIndex { index, width })?;
        let nbt = item
            .remove("nbt")
            .map(|tag| compound(tag, "nbt"))
            .transpose()?;
        blocks.push(Block {
            position,
            palette_index,
            nbt,
        });
    }
    let entities = take_list(&mut root, "entities")?
        .into_iter()
        .map(entity)
        .collect::<Result<_, _>>()?;
    Ok(Template {
        size,
        palettes,
        blocks,
        entities,
    })
}

fn palette(tag: &Tag, registry: &BlockRegistry) -> Result<Vec<StateId>, Error> {
    let entries = tag.as_list().ok_or(Error::Field("palette"))?;
    let mut palette = Vec::with_capacity(entries.len());
    for entry in entries {
        let state = entry.as_compound().ok_or(Error::Field("palette"))?;
        let id = state
            .get("id")
            .and_then(Tag::as_str)
            .ok_or(Error::Field("id"))?;
        let mut properties = Vec::new();
        if let Some(tag) = state.get("properties") {
            let values = tag.as_compound().ok_or(Error::Field("properties"))?;
            for (key, value) in values {
                let value = value.as_str().ok_or(Error::Field("properties"))?;
                properties.push((key, value));
            }
        }
        palette.push(registry.state_id(id, properties)?);
    }
    Ok(palette)
}

fn entity(tag: Tag) -> Result<Entity, Error> {
    let mut value = compound(tag, "entities")?;
    let Some([Tag::Double(x), Tag::Double(y), Tag::Double(z)]) =
        value.get("pos").and_then(Tag::as_list)
    else {
        return Err(Error::Field("pos"));
    };
    let position = [*x, *y, *z];
    if !position.into_iter().all(f64::is_finite) {
        return Err(Error::Field("pos"));
    }
    let block_position = triple(&value, "blockPos")?;
    let nbt = compound(value.remove("nbt").ok_or(Error::Field("nbt"))?, "nbt")?;
    Ok(Entity {
        position,
        block_position,
        nbt,
    })
}

fn triple(value: &Compound, key: &'static str) -> Result<[i32; 3], Error> {
    match value.get(key).and_then(Tag::as_list) {
        Some([Tag::Int(x), Tag::Int(y), Tag::Int(z)]) => Ok([*x, *y, *z]),
        _ => Err(Error::Field(key)),
    }
}

fn take_list(root: &mut Compound, key: &'static str) -> Result<Vec<Tag>, Error> {
    match root.remove(key) {
        Some(Tag::List(TagType::Compound, list)) => Ok(list),
        Some(Tag::List(TagType::End, list)) if list.is_empty() => Ok(list),
        _ => Err(Error::Field(key)),
    }
}

fn compound(tag: Tag, key: &'static str) -> Result<Compound, Error> {
    match tag {
        Tag::Compound(value) => Ok(value),
        _ => Err(Error::Field(key)),
    }
}
