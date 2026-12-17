//! Recompress one region to a new file in an empty staging directory.
//!
//! The destination must use the same region file name as the input.

use crabgen_anvil::{Compression, Limits, Region, RegionWriter};
use std::{env, error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let args = env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let [source, destination] = args.as_slice() else {
        return Err("usage: repack <source.mca> <destination-directory>".into());
    };
    let mut reader = Region::open(source)?;
    reader.audit_sidecars()?;
    let path = destination.join(reader.pos().file_name());
    let mut writer = RegionWriter::create(&path)?;
    let entries = reader.entries().collect::<Vec<_>>();
    for entry in &entries {
        let payload = reader
            .read(entry.pos, Limits::default())?
            .ok_or("missing input slot")?;
        writer.write(entry.pos, entry.timestamp, Compression::Zlib, &payload)?;
    }
    writer.finish()?;
    let mut output = Region::open(&path)?;
    if output.entries().count() != entries.len() || output.free_sectors() != 0 {
        return Err("unexpected allocation count".into());
    }
    for entry in &entries {
        let copy = output.entry(entry.pos)?.ok_or("missing output slot")?;
        if entry.timestamp != copy.timestamp
            || reader.read(entry.pos, Limits::default())?
                != output.read(entry.pos, Limits::default())?
        {
            return Err(format!("verification failed for {:?}", entry.pos).into());
        }
    }
    println!("Verified {} records in {}", entries.len(), path.display());
    Ok(())
}
