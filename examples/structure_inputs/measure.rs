//! Compare raw terrain to the partially generated records, retaining every mismatch.

use super::{Result, integer};
use crabgen::palette::{CELLS, Kind, Palette};
use crabgen_java_26_4::terrain::{Chunk, Terrain};
use crabgen_nbt::{Compound, Tag};

#[derive(Default, Debug)]
pub(super) struct Metrics {
    pub(super) chunks: usize,
    pub(super) differing_chunks: usize,
    pub(super) states: usize,
    pub(super) biomes: usize,
    pub(super) requests: usize,
    pub(super) extras: usize,
    pub(super) non_prefix: usize,
}

impl Metrics {
    pub(super) fn accumulate(&mut self, other: &Self) {
        self.chunks += other.chunks;
        self.differing_chunks += other.differing_chunks;
        self.states += other.states;
        self.biomes += other.biomes;
        self.requests += other.requests;
        self.extras += other.extras;
        self.non_prefix += other.non_prefix;
    }
}

pub(super) fn measure(root: &Compound, provider: &Terrain, actual: &Chunk) -> Result<Metrics> {
    let mut metrics = Metrics {
        chunks: 1,
        ..Metrics::default()
    };
    let mut seen = [false; 24];
    if integer(root, "yPos")? != -4 {
        return Err("wrong build height".into());
    }
    let sections = root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("missing sections")?;
    for section in sections {
        let fields = section.as_compound().ok_or("invalid section")?;
        let y = fields
            .get("Y")
            .and_then(Tag::as_byte)
            .ok_or("missing section Y")?;
        if !(-4..20).contains(&y) {
            if !fields.contains_key("block_states") && (y == -5 || y == 20) {
                continue;
            }
            return Err(format!("unexpected section Y={y}").into());
        }
        let index = usize::try_from(y + 4)?;
        if std::mem::replace(&mut seen[index], true) {
            return Err("repeated section".into());
        }
        let cells = index * CELLS..(index + 1) * CELLS;
        let blocks = Palette::decode(
            fields.get("block_states").ok_or("missing states")?,
            Kind::BlockStates,
        )?;
        let biomes = Palette::decode(fields.get("biomes").ok_or("missing biomes")?, Kind::Biomes)?;
        let states = blocks
            .entries()
            .iter()
            .map(|state| provider.blocks().state_id(&state.id, &state.properties))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let names = biomes
            .entries()
            .iter()
            .map(|name| provider.biomes().id(&name.id).ok_or("unknown biome"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        metrics.states += blocks
            .indices()
            .iter()
            .zip(&actual.blocks[cells.clone()])
            .filter(|(i, id)| states[usize::from(**i)] != **id)
            .count();
        metrics.biomes += biomes
            .indices()
            .iter()
            .zip(&actual.biomes[cells])
            .filter(|(i, id)| names[usize::from(**i)] != **id)
            .count();
    }
    if seen.contains(&false) {
        return Err("missing section".into());
    }
    metrics.differing_chunks = usize::from(metrics.states != 0);
    let groups = root
        .get("PostProcessing")
        .and_then(Tag::as_list)
        .ok_or("missing PostProcessing")?;
    if groups.len() != 24 {
        return Err("wrong section list count".into());
    }
    for (saved, flags) in groups.iter().zip(actual.updates.as_chunks::<CELLS>().0) {
        let events = offsets(flags);
        let listed = saved.as_list().ok_or("invalid postprocessing list")?;
        metrics.requests += events.len();
        if listed.starts_with(&events) {
            metrics.extras += listed.len() - events.len();
        } else {
            metrics.non_prefix += 1;
        }
    }
    Ok(metrics)
}

fn offsets(flags: &[bool; CELLS]) -> Vec<Tag> {
    let mut positions = Vec::new();
    if flags.contains(&true) {
        for x in 0..16_i16 {
            for z in 0..16_i16 {
                for y in (0..16_i16).rev() {
                    let cell = usize::from((x | z << 4 | y << 8).cast_unsigned());
                    if flags[cell] {
                        positions.push(Tag::Short(x | y << 4 | z << 8));
                    }
                }
            }
        }
    }
    positions
}
