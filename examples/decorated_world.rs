//! Write one private 512-block fixture. This tests generation and the full
//! wire format before all creature species and structures are implemented.

mod support;

use clap::Parser;
use crabgen::{
    ChunkPlan,
    decorated::{Record, Trial},
    profile::WorldSettings,
    save::{self, fresh},
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_data::DataPack;
use crabgen_nbt::{Limits, encode_gzip};
use crabgen_scheduler::{Cancellation, Pool};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    error::Error,
    fs::{self, File},
    io::Write,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Local data cache with reports for 26.4.
    data: PathBuf,
    /// Select seed 0 at the origin instead of seed 12345 at 16,384.
    #[arg(long)]
    zero: bool,
    /// Include fresh geometry and supported structure writes.
    #[arg(long)]
    structures: bool,
    /// Control run omitting all supporting records on disk.
    #[arg(long)]
    targets_only: bool,
    /// Total CPU workers for parallel phases.
    #[arg(long, default_value = "3")]
    threads: NonZeroUsize,
}

fn store<'a>(
    folder: &Path,
    records: impl Iterator<Item = &'a Record>,
    select: fn(&Record) -> Option<&[u8]>,
) -> Result<()> {
    let mut writers = BTreeMap::new();
    for record in records {
        let Some(data) = select(record) else {
            continue;
        };
        let [x, z] = record.position;
        let pos = ChunkPos::new(x, z);
        let writer = match writers.entry(pos.region().file_name()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                fs::create_dir_all(folder)?;
                let writer = RegionWriter::create(folder.join(entry.key()))?;
                entry.insert(writer)
            }
        };
        writer.write(pos, 0, Compression::Zlib, data)?;
    }
    for writer in writers.into_values() {
        writer.finish()?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let (seed, center) = if args.zero { (0, 0) } else { (12_345, 16_384) };
    let trial = Trial {
        preset: crabgen::profile::Preset::Normal,
        seed,
        structures: args.structures,
        plan: ChunkPlan::square(512, center, center)?,
    };
    let settings = WorldSettings {
        structures: args.structures,
        ..WorldSettings::normal(seed)
    };
    let data = DataPack::open(args.data)?;
    let threads = args
        .threads
        .min(crabgen::benchmark::available_threads())
        .get();
    let mut pool = Pool::new(threads, 1, u64::try_from(threads)? * 8 * 1024 * 1024)?;
    let start = Instant::now();
    let report = trial.run(&data, &mut pool, &Cancellation::default())?;
    let compute = start.elapsed();
    let world = support::new_world("decorated-dev")?;
    let folder = world.join(save::OVERWORLD);
    let support = if args.targets_only {
        &[][..]
    } else {
        report.support.as_slice()
    };
    let records = || report.records.iter().chain(support);
    store(&folder.join("region"), records(), |r| Some(&r.terrain))?;
    store(&folder.join("poi"), records(), |r| r.points.as_deref())?;
    store(&folder.join("entities"), records(), |r| {
        r.entities.as_deref()
    })?;
    // Isolate save handling from spawn selection. Test clients do not join.
    let metadata = fresh::metadata(settings, "CrabGen decoration probe", [center, 128, center])?;
    fs::create_dir_all(world.join("data/minecraft"))?;
    for (name, doc) in [
        (save::GENERATION, metadata.generation),
        (save::LEVEL, metadata.level),
    ] {
        let mut file = File::create_new(world.join(name))?;
        file.write_all(&encode_gzip(&doc, Limits::default())?)?;
        file.sync_all()?;
    }
    println!("{} additional partial terrain records", support.len());
    let coverage = save::verify(&world, settings, &trial.plan)?;
    let population: usize = report.records.iter().map(|r| r.creatures).sum();
    let residents: usize = report.records.iter().map(|r| r.residents).sum();
    let carts: usize = report.records.iter().map(|r| r.carts).sum();
    let elders: usize = report.records.iter().map(|r| r.guardians).sum();
    println!(
        "Seed {seed}, {threads} workers, {} prepared, {} slots, {coverage:?}",
        report.prepared, report.slots
    );
    println!(
        "Compute {compute:?}, total with save and readback {:?}",
        start.elapsed()
    );
    println!(
        "Carts {carts}, guardians {elders}, template residents {residents}, creatures {population}. Unplaced families {:?}",
        report.missing
    );
    println!("{}", world.display());
    Ok(())
}
