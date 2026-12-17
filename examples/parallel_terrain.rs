//! Compare one-worker and shared-worker terrain in memory. This diagnostic
//! keeps the serial reference arrays for exact comparisons, never saves chunks.
use clap::{Parser, ValueEnum};
use crabgen::ChunkPlan;
use crabgen_data::DataPack;
use crabgen_java_26_4::terrain::{Chunk, Terrain};
use crabgen_scheduler::{Job, Outcome, Pool};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Case {
    Region,
    Origin,
    Pilot,
    Mixed,
}

#[derive(Parser)]
struct Args {
    /// Local 26.4 profile including reports.
    data: PathBuf,
    #[arg(long, value_enum)]
    case: Case,
    /// Parallel counts to compare after the single-worker reference.
    #[arg(long,value_delimiter=',',default_value="4",value_parser=clap::value_parser!(u16).range(2..=64))]
    workers: Vec<u16>,
    /// Side in blocks. The default full test needs about 500 MiB of reference data per world.
    #[arg(long,default_value_t=512,value_parser=clap::value_parser!(u32).range(1..=512))]
    side: u32,
}

struct World {
    plan: ChunkPlan,
    terrain: Terrain,
}

#[derive(Default)]
struct Activity {
    now: AtomicUsize,
    peak: AtomicUsize,
}

impl Activity {
    fn enter(&self) {
        let current = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(current, Ordering::SeqCst);
    }
    fn leave(&self) {
        self.now.fetch_sub(1, Ordering::SeqCst);
    }
}

type Reference = BTreeMap<(usize, [i32; 2]), Chunk>;

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::try_parse()?;
    let data = DataPack::open(args.data)?;
    let specs: &[(i64, i32)] = match args.case {
        Case::Region => &[(12_345, 256)],
        Case::Origin => &[(0, 0)],
        Case::Pilot => &[(12_345, 16_384)],
        Case::Mixed => &[(12_345, 16_384), (0, 0)],
    };
    let mut worlds = Vec::new();
    for &(seed, center) in specs {
        worlds.push(World {
            plan: ChunkPlan::square(args.side, center, center)?,
            terrain: Terrain::overworld(&data, seed)?,
        });
    }
    let mut reference = Reference::new();
    run(&worlds, 1, &mut reference)?;
    for workers in args.workers {
        run(&worlds, usize::from(workers), &mut reference)?;
    }
    Ok(())
}

fn run(worlds: &[World], workers: usize, reference: &mut Reference) -> Result<(), Box<dyn Error>> {
    let mut pool = Pool::new(workers, worlds.len(), 64 * 1024 * 1024)?;
    let jobs = worlds
        .iter()
        .map(|world| {
            let stream = world.plan.regions().flat_map(|region| region.chunks());
            Job::new(stream, 1024 * 1024)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let busy: Vec<_> = worlds.iter().map(|_| Activity::default()).collect();
    let all = Activity::default();
    let mut seen = BTreeSet::new();
    let overlap = AtomicBool::new(false);
    let start = Instant::now();
    let report = pool.run(
        jobs,
        |_| {
            worlds
                .iter()
                .map(|w| w.terrain.worker())
                .collect::<Vec<_>>()
        },
        |state, task| {
            let job = task.id.job;
            let position = [task.item.x, task.item.z];
            all.enter();
            busy[job].enter();
            if busy
                .iter()
                .enumerate()
                .any(|(index, active)| index != job && active.now.load(Ordering::SeqCst) > 0)
            {
                overlap.store(true, Ordering::SeqCst);
            }
            let chunk = state[job].generate_terrain(position);
            busy[job].leave();
            all.leave();
            chunk.map_err(|e| format!("world {job}, {position:?}: {e}"))
        },
        |id, chunk| {
            let key = (id.job, chunk.position);
            if !seen.insert(key) {
                return Err(format!("Repeated {key:?}"));
            }
            if workers == 1 {
                reference.insert(key, chunk);
            } else {
                let expected = reference
                    .get(&key)
                    .ok_or_else(|| format!("Unexpected {key:?}"))?;
                if chunk.blocks != expected.blocks
                    || chunk.biomes != expected.biomes
                    || chunk.updates != expected.updates
                {
                    return Err(format!("Mismatch for {key:?}"));
                }
            }
            Ok(())
        },
    )?;
    let elapsed = start.elapsed();
    for (id, job) in report.jobs.into_iter().enumerate() {
        if job.outcome != Outcome::Completed || job.delivered != worlds[id].plan.chunk_count() {
            return Err(format!("World {id} failed: {job:?}").into());
        }
    }
    let peaks = busy
        .iter()
        .map(|active| active.peak.load(Ordering::SeqCst))
        .collect::<Vec<_>>();
    let peak = all.peak.load(Ordering::SeqCst);
    let simultaneous = overlap.load(Ordering::SeqCst);
    println!(
        "{workers} workers, {} chunks, {elapsed:?}, running peak {peak}, per job {peaks:?}, concurrent jobs {simultaneous}, reserved {} bytes",
        reference.len(),
        report.peak_reserved
    );
    Ok(())
}
