//! Copy a region under its original name, then remove one specified chunk
//! from the copy. Refuse existing destinations and absent selections.
use crabgen_anvil::{ChunkPos, Limits, Region, RegionEdit, RegionWriter};
use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn Error>> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [source, destination, x, z] = args.as_slice() else {
        return Err("usage: edit_copy <source.mca> <new-directory> <chunk-x> <chunk-z>".into());
    };
    let remove = ChunkPos::new(
        x.to_str().ok_or("invalid chunk X")?.parse()?,
        z.to_str().ok_or("invalid chunk Z")?.parse()?,
    );
    let source = PathBuf::from(source);
    let mut input = Region::open(&source)?;
    input.audit_sidecars()?;
    let entries = input.entries().collect::<Vec<_>>();
    if entries.len() < 2 || input.entry(remove)?.is_none() {
        return Err("supply a region with two or more entries and an occupied chunk".into());
    }
    fs::create_dir(destination)?;
    let path = Path::new(destination).join(input.pos().file_name());
    let limits = Limits::default();
    let mut writer = RegionWriter::create(&path)?;
    for entry in &entries {
        let bytes = input
            .read_raw(entry.pos, limits)?
            .ok_or("missing input record")?;
        writer.write_raw(entry.pos, entry.timestamp, entry.compression, &bytes)?;
    }
    writer.finish()?;

    let mut edit = RegionEdit::open(&path, limits)?;
    if !edit.delete(remove)? {
        return Err("record disappeared".into());
    }
    let report = edit.commit()?;
    let mut output = Region::open(&path)?;
    output.audit_sidecars()?;
    if output.free_sectors() != 0
        || output.entry(remove)?.is_some()
        || output.entries().count() + 1 != entries.len()
    {
        return Err("unexpected allocation after compaction".into());
    }
    for entry in entries.iter().filter(|e| e.pos != remove) {
        let copy = output.entry(entry.pos)?.ok_or("missing output record")?;
        if entry.timestamp != copy.timestamp
            || entry.compression != copy.compression
            || input.read_raw(entry.pos, limits)? != output.read_raw(entry.pos, limits)?
        {
            return Err(format!("unexpected record change at {:?}", entry.pos).into());
        }
    }
    println!(
        "Verified {} records, {} bytes staged, {} bytes reclaimed",
        report.records,
        report.staging_bytes,
        report.reclaimed_bytes()
    );
    Ok(())
}
