//! Default world preset validation and generator NBT.

use super::{BIOME, DataPack, Error, LAYERS, STRUCTURE_SETS};
use crabgen_nbt::{Compound, Tag, TagType};
use serde_json::json;

const FLAT: &str = "minecraft:flat";

pub(super) fn check_preset(data: &DataPack) -> Result<(), Error> {
    let preset = data.worldgen("world_preset", FLAT)?;
    let expected = json!({
        "type":"minecraft:overworld",
        "generator":{
            "type":FLAT,
            "settings":{
                "biome":BIOME,
                "features":false,
                "lakes":false,
                "layers":LAYERS.map(|(block,height)|json!({"block":block,"height":height})),
                "structure_overrides":STRUCTURE_SETS,
            },
        },
    });
    if preset["dimensions"]["minecraft:overworld"] != expected {
        return Err(Error::Settings);
    }
    Ok(())
}

fn text(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

/// Build the Overworld `generator` compound in the world's generation settings.
/// The outer dimension type stays `minecraft:overworld`. Structure overrides
/// remain present when world-level structure generation is disabled.
#[must_use]
pub fn generator() -> Compound {
    let layers = LAYERS
        .into_iter()
        .map(|(block, height)| {
            Tag::Compound(Compound::from([
                ("block".into(), text(block)),
                ("height".into(), Tag::Int(height)),
            ]))
        })
        .collect();
    let sets = STRUCTURE_SETS.into_iter().map(text).collect();
    let settings = Compound::from([
        ("biome".into(), text(BIOME)),
        ("features".into(), Tag::Byte(0)),
        ("lakes".into(), Tag::Byte(0)),
        ("layers".into(), Tag::List(TagType::Compound, layers)),
        (
            "structure_overrides".into(),
            Tag::List(TagType::String, sets),
        ),
    ]);
    Compound::from([
        ("type".into(), text(FLAT)),
        ("settings".into(), Tag::Compound(settings)),
    ])
}

/// Check a decoded Overworld generator against the stock 26.4 default.
/// Requires the exact typed settings emitted by the vanilla codec. Custom
/// layers, omitted settings and alternate structure overrides are rejected.
#[must_use]
pub fn matches_generator(input: &Compound) -> bool {
    input == &generator()
}
