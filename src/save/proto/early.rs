//! Early dependencies of a full chunk. See the paired direct JVM probes
//! in docs/project/chunk-dependencies.md for section and status boundaries.

use super::{Compound, Document, Error, JAVA_26_4, Tag, TagType, noise_palette, terrain};
use crate::profile::Dimension;

#[cfg(test)]
mod tests;

/// Encode a fresh `minecraft:structure_starts` record for one owner.
///
/// Supply the `structures` compound for this owner, including any changes to
/// piece flags from neighboring placements. This stage has no references to
/// other starts, so `References` is cleared even if populated by the caller.
///
/// # Errors
///
/// Rejects an out-of-bounds chunk or malformed structure table.
pub fn structure_starts(
    dimension: Dimension,
    position: [i32; 2],
    mut structures: Compound,
) -> Result<Document, Error> {
    validate(position, &structures)?;
    structures.insert("References".into(), Tag::Compound(Compound::new()));
    let sections = JAVA_26_4.sections(dimension).map(section).collect();
    Ok(record(
        dimension,
        position,
        "minecraft:structure_starts",
        sections,
        structures,
    ))
}

/// Encode a fresh `minecraft:noise_biomes` record.
///
/// Supply the completed `structures` compound with local starts and ordered
/// references from the eight-chunk neighborhood. Provide one 4×4×4 palette
/// input per section, from bottom to top, in X-fast then Z then Y order.
/// The block-resolution palettes remain at their initial values.
///
/// # Errors
///
/// Rejects malformed positions, structure tables, section counts or unknown
/// noise biome IDs.
pub fn noise_biomes<'a, M: Copy + Ord>(
    dimension: Dimension,
    position: [i32; 2],
    structures: Compound,
    noise: &[[M; 64]],
    mut lookup: impl FnMut(M) -> Option<&'a str>,
) -> Result<Document, Error> {
    validate(position, &structures)?;
    let range = JAVA_26_4.sections(dimension);
    if noise.len() != range.len() {
        return Err(Error::NoiseSections(noise.len()));
    }
    let mut sections = Vec::with_capacity(noise.len());
    for (y, quarts) in range.zip(noise) {
        let mut fields = section(y);
        fields.insert(
            "noise_biomes".into(),
            noise_palette(y, quarts, &mut lookup)?,
        );
        sections.push(fields);
    }
    Ok(record(
        dimension,
        position,
        "minecraft:noise_biomes",
        sections,
        structures,
    ))
}

fn validate([x, z]: [i32; 2], structures: &Compound) -> Result<(), Error> {
    if [x, z]
        .into_iter()
        .any(|v| !(-1_875_000..1_875_000).contains(&v))
    {
        return Err(terrain::Error::Position([x, z]).into());
    }
    let (Some(Tag::Compound(owners)), Some(Tag::Compound(references))) =
        (structures.get("starts"), structures.get("References"))
    else {
        return Err(Error::Field("structures"));
    };
    for start in owners.values() {
        let Some(start) = start.as_compound() else {
            return Err(Error::Field("structures.starts"));
        };
        if start.get("ChunkX") != Some(&Tag::Int(x)) || start.get("ChunkZ") != Some(&Tag::Int(z)) {
            return Err(Error::Field("structure owner"));
        }
    }
    if references.values().any(|v| !matches!(v, Tag::LongArray(_))) {
        return Err(Error::Field("structures.References"));
    }
    Ok(())
}

fn section(y: i8) -> Compound {
    let single = |id: &str| {
        Tag::Compound(Compound::from([(
            "palette".into(),
            Tag::List(TagType::String, vec![Tag::String(id.into())]),
        )]))
    };
    Compound::from([
        ("Y".into(), Tag::Byte(y)),
        ("block_states".into(), single("minecraft:air")),
        ("biomes".into(), single("minecraft:plains")),
    ])
}

fn record(
    dimension: Dimension,
    [x, z]: [i32; 2],
    status: &str,
    sections: Vec<Compound>,
    structures: Compound,
) -> Document {
    let empty = || Tag::List(TagType::End, Vec::new());
    let marks = Tag::List(TagType::List, vec![empty(); sections.len()]);
    let fields = sections.into_iter().map(Tag::Compound).collect();
    let y = i32::from(JAVA_26_4.sections(dimension).start);
    let root = Compound::from([
        ("DataVersion".into(), Tag::Int(JAVA_26_4.data_version())),
        ("xPos".into(), Tag::Int(x)),
        ("yPos".into(), Tag::Int(y)),
        ("zPos".into(), Tag::Int(z)),
        ("LastUpdate".into(), Tag::Long(0)),
        ("InhabitedTime".into(), Tag::Long(0)),
        ("status".into(), Tag::String(status.into())),
        ("Heightmaps".into(), Tag::Compound(Compound::new())),
        ("PostProcessing".into(), marks),
        ("sections".into(), Tag::List(TagType::Compound, fields)),
        ("structures".into(), Tag::Compound(structures)),
        ("block_entities".into(), empty()),
        ("entities".into(), empty()),
        ("block_ticks".into(), empty()),
        ("fluid_ticks".into(), empty()),
    ]);
    Document {
        name: String::new(),
        root,
    }
}
