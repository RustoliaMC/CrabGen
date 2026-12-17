//! Compare fresh POI records to every present and absent slot in a stopped
//! 26.4 square. Reads terrain block palettes independently of the POI store.

use clap::Parser;
use crabgen::{
    ChunkPlan,
    palette::{CELLS, Kind, Palette},
    profile::WorldSettings,
    save::{self, Store},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{heightmaps::VOLUME, poi::Rules};
use crabgen_nbt::{Document, Tag};
use std::{collections::BTreeMap, error::Error, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Pinned 26.4 cache with registry reports.
    data: PathBuf,
    /// Stopped normal Overworld with fresh POI tickets.
    world: PathBuf,
    /// Expected signed world seed.
    #[arg(long, allow_negative_numbers = true, default_value_t = 12345)]
    seed: i64,
    /// Side in blocks.
    #[arg(long, default_value_t = 512)]
    side: u32,
    /// Absolute center block X and Z.
    #[arg(long,num_args=2,allow_negative_numbers=true,default_values_t=[16_384,16_384])]
    center: Vec<i32>,
}

fn volume(doc: &Document, blocks: &BlockRegistry) -> Result<Vec<StateId>> {
    let mut out = vec![StateId::new(0); VOLUME];
    let sections = doc
        .root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("missing sections")?;
    // visit_records has already validated that all block sections occur once.
    for section in sections {
        let fields = section.as_compound().ok_or("invalid section")?;
        let y = fields.get("Y").and_then(Tag::as_byte).ok_or("missing Y")?;
        if !(-4..20).contains(&y) {
            continue;
        }
        let palette = Palette::decode(
            fields.get("block_states").ok_or("missing block palette")?,
            Kind::BlockStates,
        )?;
        let ids = palette
            .entries()
            .iter()
            .map(|item| blocks.state_id(&item.id, &item.properties))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let start = usize::try_from(y + 4)? * CELLS;
        for (cell, &index) in out[start..start + CELLS].iter_mut().zip(palette.indices()) {
            *cell = ids[usize::from(index)];
        }
    }
    Ok(out)
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let [x, z] = *args.center.as_slice() else {
        return Err("expected center X and Z".into());
    };
    let plan = ChunkPlan::square(args.side, x, z)?;
    let data = DataPack::open(&args.data)?;
    let blocks = BlockRegistry::load(&data)?;
    let rules = Rules::load(&data, &blocks)?;
    let mut expected = BTreeMap::new();
    let mut section_count = 0;
    let mut points = 0;
    let mut negative = 0;
    // A region's terrain is visited before any of its POIs. Retain only
    // expected nonempty documents and remove each as it matches.
    let coverage = save::visit_records(
        &args.world,
        WorldSettings::normal(args.seed),
        &plan,
        |record| -> Result<()> {
            let chunk = record.entry.pos;
            let key = [chunk.x, chunk.z];
            match record.store {
                Store::Terrain => {
                    let cells = volume(&record.document, &blocks)?;
                    if let Some(doc) = rules.record(key, &cells)? {
                        expected.insert(key, doc);
                    }
                }
                Store::Poi => {
                    let doc = expected
                        .remove(&key)
                        .ok_or_else(|| format!("unexpected POI slot at {key:?}"))?;
                    if doc != record.document {
                        return Err(format!("POI record differs at {key:?}").into());
                    }
                    negative += usize::from(chunk.x < 0 || chunk.z < 0);
                    let sections = doc.root["Sections"]
                        .as_compound()
                        .ok_or("invalid POI sections")?;
                    section_count += sections.len();
                    for row in sections.values() {
                        let records = row
                            .as_compound()
                            .and_then(|t| t.get("Records"))
                            .and_then(Tag::as_list)
                            .ok_or("invalid point list")?;
                        points += records.len();
                    }
                }
                Store::Entities => (),
            }
            Ok(())
        },
    )?;
    if let Some(key) = expected.keys().next() {
        return Err(format!("missing POI slot at {key:?}").into());
    }
    println!(
        "{} chunks, {} absent slots, {} occupied ({negative} with negative coordinates), {section_count} sections, {points} points, all matched",
        coverage.terrain,
        coverage.terrain - coverage.poi,
        coverage.poi
    );
    Ok(())
}
