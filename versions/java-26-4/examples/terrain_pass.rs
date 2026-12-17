//! Development timing for one uncarved stage. No files are generated.
//! This diagnostic excludes setup, carving, features, structures and storage.

use crabgen_data::DataPack;
use crabgen_java_26_4::terrain::{Terrain, Worker};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    time::Instant,
};

fn trial(worker: &mut Worker<'_>) -> Result<u64, Box<dyn Error>> {
    let mut check = DefaultHasher::new();
    for z in 1008..1016 {
        for x in 1008..1016 {
            let chunk = worker.uncarved([x, z])?;
            chunk.blocks.hash(&mut check);
            chunk.biomes.hash(&mut check);
            chunk.updates.hash(&mut check);
        }
    }
    Ok(check.finish())
}

fn main() -> Result<(), Box<dyn Error>> {
    let data = DataPack::open(std::env::args_os().nth(1).ok_or("expected profile path")?)?;
    let source = Terrain::overworld(&data, 12_345)?;
    let mut worker = source.worker();
    let reference = trial(&mut worker)?;
    for run in 1..=3 {
        let start = Instant::now();
        let hash = trial(&mut worker)?;
        let elapsed = start.elapsed();
        if hash != reference {
            return Err("worker changed output across passes".into());
        }
        println!("trial {run}, 64 uncarved chunks in {elapsed:?}, hash {hash:016x}");
    }
    Ok(())
}
