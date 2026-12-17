//! Re-encode the vanilla pilot selection into a fresh test directory.
//! This deliberately omits unselected slots and is not a playable save export.

use clap::Parser;
use crabgen::{
    profile::{Dimension, WorldSettings},
    save::{self, GENERATION, LEVEL, OVERWORLD, Record},
};
use crabgen_anvil::{Compression, RegionWriter};
use crabgen_nbt::{Limits, encode, encode_gzip};
use std::{
    error::Error,
    fs::{self, File},
    io::Write,
    path::PathBuf,
};

#[derive(Debug, Parser)]
struct Args {
    /// Stopped vanilla 26.4 world.
    source: PathBuf,
    /// New fixture directory alongside or outside the source.
    output: PathBuf,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::try_parse()?;
    let source = args.source.canonicalize()?;
    let parent = args
        .output
        .parent()
        .ok_or("Expected a new directory name")?;
    let parent = if parent.as_os_str().is_empty() {
        std::env::current_dir()?
    } else {
        parent.canonicalize()?
    };
    if parent.starts_with(&source) {
        return Err("Output must be outside the source save".into());
    }
    let plan = WorldSettings::normal(12345).square(Dimension::Overworld, 512, 16384, 16384)?;
    let metadata = save::inspect(&source)?;
    if metadata.settings != plan.settings {
        return Err("Expected normal pilot settings and seed 12345".into());
    }
    fs::create_dir(&args.output)?;
    fs::create_dir_all(args.output.join("data/minecraft"))?;
    for (path, doc) in [(LEVEL, metadata.level), (GENERATION, metadata.generation)] {
        let mut file = File::create_new(args.output.join(path))?;
        file.write_all(&encode_gzip(&doc, Limits::default())?)?;
        file.sync_all()?;
    }
    let mut current: Option<(PathBuf, RegionWriter)> = None;
    let counts = save::visit_records(
        &source,
        plan.settings,
        &plan.chunks,
        |record: Record| -> Result<(), Box<dyn Error>> {
            let dir = args.output.join(OVERWORLD).join(record.store.directory());
            let entry = record.entry;
            let path = dir.join(entry.pos.region().file_name());
            if current.as_ref().is_none_or(|(last, _)| *last != path) {
                if let Some((_, writer)) = current.take() {
                    writer.finish()?;
                }
                fs::create_dir_all(&dir)?;
                let writer = RegionWriter::create(&path)?;
                current = Some((path, writer));
            }
            let (_, writer) = current.as_mut().ok_or("Missing output region")?;
            let bytes = encode(&record.document, Limits::default())?;
            writer.write(entry.pos, entry.timestamp, Compression::Zlib, &bytes)?;
            Ok(())
        },
    )?;
    if let Some((_, writer)) = current {
        writer.finish()?;
    }
    if save::verify(&args.output, plan.settings, &plan.chunks)? != counts {
        return Err("Coverage changed during re-encoding".into());
    }
    println!("Re-encoded and re-read {counts:?}");
    Ok(())
}
