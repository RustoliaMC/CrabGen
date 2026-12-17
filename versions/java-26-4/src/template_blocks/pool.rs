//! Shared template loading and clipped jigsaw element dispatch.

#[cfg(test)]
pub(crate) mod fixture;

use super::{
    BlockRegistry, Bounds, Compound, DataPack, Error, JigsawReplacement, OreWorld, PaletteSource,
    Pos, Prepared, Random, Rotation, Settings, Tag, Transform, decoration,
};
use crate::pieces::Generated;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(crate) struct Resource {
    pub(crate) template: Prepared,
    pub(crate) connectors: JigsawReplacement,
}

pub(crate) fn resources(
    data: &DataPack,
    registry: &BlockRegistry,
    prefixes: &[&str],
) -> Result<BTreeMap<String, Resource>, Error> {
    let ids: Vec<_> = data
        .paths()
        .filter_map(|path| {
            let id = path
                .strip_prefix("data/minecraft/structure/")?
                .strip_suffix(".nbt")?;
            prefixes
                .iter()
                .any(|prefix| id.starts_with(prefix))
                .then_some(id)
        })
        .collect();
    let prepared = Prepared::load_many(data, registry, &ids)?;
    let mut templates = BTreeMap::new();
    for (id, mut template) in ids.into_iter().zip(prepared) {
        let connectors = JigsawReplacement::bind(&mut template, registry)?;
        templates.insert(
            format!("minecraft:{id}"),
            Resource {
                template,
                connectors,
            },
        );
    }
    Ok(templates)
}

/// Dispatch top-level placed features and ordered single-template elements.
/// Stock nested lists contain only templates, with a shared pivot and clip.
pub(crate) fn visit<W: OreWorld, E: From<Error>>(
    world: &mut W,
    chunk: [i32; 2],
    start: &Generated,
    random: &mut Random,
    mut place: impl FnMut(&mut W, &Compound, Settings, &mut Random) -> Result<bool, Error>,
    mut feature: impl FnMut(&mut W, &str, Pos, &mut Random) -> Result<(), E>,
) -> Result<(), E> {
    if chunk
        .into_iter()
        .any(|v| !(-1_875_000..1_875_000).contains(&v))
    {
        return Err(Error::from(decoration::Error::Chunk(chunk)).into());
    }
    let [x, z] = chunk.map(|v| v * 16);
    let (bottom, top) = if start.structure() == "minecraft:bastion_remnant" {
        (1, 255)
    } else {
        (-63, 319)
    };
    let clip = Bounds {
        min: [x, bottom, z],
        max: [x + 15, top, z + 15],
    };
    for child in start.children() {
        if !intersects(child, clip)? {
            continue;
        }
        let elem = child
            .get("pool_element")
            .and_then(Tag::as_compound)
            .ok_or(Error::Field("pool_element"))?;
        let transform = transform(child)?;
        let settings = Settings {
            transform,
            clip: Some(clip),
            palette: PaletteSource::Origin,
            waterlogging: true,
            ignore_entities: false,
            known_shape: true,
        };

        match text(elem, "element_type")? {
            "minecraft:feature_pool_element" if text(elem, "projection")? == "rigid" => {
                feature(world, text(elem, "feature")?, transform.origin, random)?;
            }
            "minecraft:list_pool_element" if text(elem, "projection")? == "rigid" => {
                let elements = elem
                    .get("elements")
                    .and_then(Tag::as_list)
                    .filter(|parts| !parts.is_empty())
                    .ok_or(Error::Field("elements"))?;
                for part in elements {
                    let single = part.as_compound().ok_or(Error::Field("list element"))?;
                    if !place(world, single, settings, random)? {
                        break;
                    }
                }
            }
            _ => {
                place(world, elem, settings, random)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn text<'a>(tag: &'a Compound, key: &'static str) -> Result<&'a str, Error> {
    tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key))
}

fn intersects(child: &Compound, clip: Bounds) -> Result<bool, Error> {
    let Some(Tag::IntArray(bounds)) = child.get("BB") else {
        return Err(Error::Field("BB"));
    };
    if bounds.len() != 6 || (0..3).any(|i| bounds[i] > bounds[i + 3]) {
        return Err(Error::Field("BB"));
    }
    Ok((0..3).all(|i| bounds[i] <= clip.max[i] && bounds[i + 3] >= clip.min[i]))
}

fn transform(child: &Compound) -> Result<Transform, Error> {
    if text(child, "id")? != "minecraft:jigsaw" || child.contains_key("liquid_settings") {
        return Err(Error::Field("jigsaw pool settings"));
    }
    let rotation = match text(child, "rotation")? {
        "NONE" => Rotation::None,
        "CLOCKWISE_90" => Rotation::Clockwise90,
        "CLOCKWISE_180" => Rotation::Clockwise180,
        "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
        _ => return Err(Error::Field("rotation")),
    };
    let field = |key| {
        child
            .get(key)
            .and_then(Tag::as_int)
            .ok_or(Error::Field(key))
    };
    Ok(Transform {
        origin: [field("PosX")?, field("PosY")?, field("PosZ")?],
        rotation,
        ..Transform::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_bounds_are_invalid() {
        let clip = Bounds {
            min: [0; 3],
            max: [15; 3],
        };
        assert!(intersects(&Compound::new(), clip).is_err());
        let bad = Compound::from([("BB".into(), Tag::IntArray(vec![0, 0, 0, 1, -1, 1]))]);
        assert!(intersects(&bad, clip).is_err());
    }
}
