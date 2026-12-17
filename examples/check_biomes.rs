//! Compare freshly computed biome identifiers against every saved cell.
//! Requires an existing, stopped normal Overworld and a local data profile.

use clap::Parser;
use crabgen::{
    ChunkPlan,
    palette::{Kind, Palette},
    profile::WorldSettings,
    save::{self, Store},
};
use crabgen_data::DataPack;
use crabgen_java_26_4::biomes::Biomes;
use crabgen_nbt::Tag;
use std::{error::Error, path::PathBuf};

#[derive(Debug, Parser)]
struct Args {
    /// Data cache prepared with reports.
    data: PathBuf,
    /// Reference save containing the requested full chunks.
    world: PathBuf,
    #[arg(long, default_value_t = 12345, allow_negative_numbers = true)]
    seed: i64,
    #[arg(long, default_value_t = 512)]
    side: u32,
    #[arg(long, default_value_t = 16384, allow_negative_numbers = true)]
    x: i32,
    #[arg(long, default_value_t = 16384, allow_negative_numbers = true)]
    z: i32,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::try_parse()?;
    let chunks = ChunkPlan::square(args.side, args.x, args.z)?;
    let profile = DataPack::open(&args.data)?;
    let source = Biomes::overworld(&profile, args.seed)?;
    let mut sampler = source.sampler();
    let mut total = 0_u64;
    let mut mismatches = 0_u64;
    let mut affected = 0_u64;
    let coverage = save::visit_records(
        &args.world,
        WorldSettings::normal(args.seed),
        &chunks,
        |record| -> Result<(), Box<dyn Error>> {
            if record.store != Store::Terrain {
                return Ok(());
            }
            let before = mismatches;
            let pos = record.entry.pos;
            let sections = record
                .document
                .root
                .get("sections")
                .and_then(Tag::as_list)
                .ok_or("missing sections")?;
            for section in sections {
                let fields = section.as_compound().ok_or("invalid section")?;
                let y = i32::from(fields.get("Y").and_then(Tag::as_byte).ok_or("missing Y")?);
                if !(-4..20).contains(&y) {
                    continue;
                }
                let actual = sampler.section([pos.x, y, pos.z])?;
                let saved =
                    Palette::decode(fields.get("biomes").ok_or("missing biomes")?, Kind::Biomes)?;
                for (index, (&id, expected)) in actual.iter().zip(saved.states()).enumerate() {
                    let key = source.name(id).ok_or("unregistered biome")?;
                    total += 1;
                    if key != expected.id {
                        mismatches += 1;
                        if mismatches <= 10 {
                            let i = i32::try_from(index)?;
                            eprintln!(
                                "Block ({},{},{}) expected {}, got {key}",
                                pos.x * 16 + i % 16,
                                y * 16 + i / 256,
                                pos.z * 16 + (i / 16) % 16,
                                expected.id
                            );
                        }
                    }
                }
            }
            affected += u64::from(before != mismatches);
            Ok(())
        },
    )?;
    println!(
        "{} chunks, {total} biome cells, {mismatches} differences in {affected} chunks",
        coverage.terrain
    );
    if mismatches != 0 || total != chunks.chunk_count() * 24 * 4096 {
        return Err("Biome comparison failed".into());
    }
    Ok(())
}
