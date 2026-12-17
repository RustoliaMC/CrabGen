//! Measure normal 26.4 Overworld terrain without creating a save.
//!
//! The workload includes carved terrain, biomes and an order-independent
//! checksum. Structures, decoration, entities, lighting and disk writes are
//! excluded. Treat these numbers as stage diagnostics only.

use crate::ChunkPlan;
use crabgen_data::DataPack;
use crabgen_java_26_4::terrain::{self, Chunk, Terrain};
use crabgen_scheduler::{Job, Outcome, Pool};
use sha2::{Digest, Sha256};
use std::{
    num::NonZeroUsize,
    path::PathBuf,
    time::{Duration, Instant},
};

pub use crabgen_scheduler::Cancellation;

/// All worlds in a single measurement share the selection and CPU budget.
#[derive(Debug, Clone)]
pub struct Request {
    /// Path to the local cache, including block and biome reports.
    pub data: PathBuf,
    /// One resolved signed seed per world, preserving input order.
    pub seeds: Vec<i64>,
    /// The same square of chunks for each seed.
    pub plan: ChunkPlan,
    /// Upper bound on worker threads. Also capped by hardware and work size.
    pub threads: NonZeroUsize,
}

/// Aggregate progress in memory. This never indicates durable save progress.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// Number of chunks generated and hashed across all worlds.
    pub completed: u64,
    /// Total requested number of chunks.
    pub total: u64,
    /// Time since launching the pool, excluding profile and world setup.
    pub elapsed: Duration,
}

/// One successful run. No terrain remains resident when this is returned.
#[derive(Debug, Clone)]
pub struct Report {
    /// Time to load and verify data and build all world samplers.
    pub preparation: Duration,
    /// Final generation counts and wall time.
    pub progress: Progress,
    /// Actual CPU worker limit.
    pub threads: usize,
    /// A reproducibility check per submitted seed in submission order.
    pub checksums: Vec<Checksum>,
}

/// Order-independent diagnostic. This is not a content authentication code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Checksum([u8; 32]);

impl std::fmt::Display for Checksum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// A benchmark must never report throughput for incomplete work.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid number of input worlds.
    #[error("Benchmark needs at least one seed and a representable total chunk count")]
    Workload,
    /// The data directory did not contain the required verified profile.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Failed to prepare a supported world.
    #[error("Cannot prepare seed {seed}: {source}")]
    World {
        /// Resolved world seed.
        seed: i64,
        /// Provider error.
        #[source]
        source: terrain::Error,
    },
    /// The CPU pool could not execute the ready streams.
    #[error(transparent)]
    Pool(#[from] crabgen_scheduler::Error),
    /// A provider failed during generation.
    #[error("Terrain generation failed for seed {seed} chunk {position:?}: {source}")]
    Chunk {
        /// Resolved world seed.
        seed: i64,
        /// Absolute chunk X and Z.
        position: [i32; 2],
        /// Provider error.
        #[source]
        source: terrain::Error,
    },
    /// Cancellation was observed at a task boundary.
    #[error("Terrain benchmark cancelled")]
    Cancelled,
    /// Internal completion count does not match the requested selection.
    #[error("Incomplete terrain benchmark")]
    Incomplete,
}

/// Default and maximum CPU count available to the current process.
#[must_use]
pub fn available_threads() -> NonZeroUsize {
    std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN)
}

impl Progress {
    /// Chunks per second, including the diagnostic digest.
    #[must_use]
    pub fn rate(self) -> f64 {
        if self.elapsed.is_zero() {
            0.0
        } else {
            Duration::from_secs(self.completed).as_secs_f64() / self.elapsed.as_secs_f64()
        }
    }
}

impl Request {
    /// Run on a coordinator thread, reporting each delivered result to the
    /// callback. Cancel via `stop`. Workers finish current chunks before exit.
    ///
    /// # Errors
    ///
    /// Fails on cancellation, missing or invalid local inputs, CPU pool errors
    /// or generation errors. All worlds use fresh normal Overworld terrain.
    pub fn run(
        &self,
        stop: &Cancellation,
        mut progress: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let count = u64::try_from(self.seeds.len()).map_err(|_| Error::Workload)?;
        let total = self
            .plan
            .chunk_count()
            .checked_mul(count)
            .filter(|n| *n > 0)
            .ok_or(Error::Workload)?;
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        let started = Instant::now();
        let data = DataPack::open(&self.data)?;
        let threads = self
            .threads
            .min(available_threads())
            .get()
            .min(usize::try_from(total).unwrap_or(usize::MAX));
        let mut report = Report {
            threads,
            preparation: Duration::ZERO,
            progress: Progress {
                completed: 0,
                total,
                elapsed: Duration::ZERO,
            },
            checksums: Vec::with_capacity(self.seeds.len()),
        };
        // Bound resident samplers and per-worker scratch independently of
        // the number of seeds in the request. Each group shares a CPU pool.
        for seeds in self.seeds.chunks(4) {
            let mut worlds = Vec::with_capacity(seeds.len());
            for &seed in seeds {
                if stop.cancelled() {
                    return Err(Error::Cancelled);
                }
                worlds.push(
                    Terrain::overworld(&data, seed)
                        .map_err(|source| Error::World { seed, source })?,
                );
            }
            self.measure(seeds, &worlds, &mut report, stop, &mut progress)?;
        }
        if report.progress.completed != total {
            return Err(Error::Incomplete);
        }
        report.preparation = started.elapsed().saturating_sub(report.progress.elapsed);
        Ok(report)
    }

    fn measure(
        &self,
        seeds: &[i64],
        worlds: &[Terrain],
        run: &mut Report,
        stop: &Cancellation,
        progress: &mut impl FnMut(Progress),
    ) -> Result<(), Error> {
        // A chunk and its hash buffer both hold five bytes per block. The
        // samplers and worker scratch are separate from task reservations.
        const BYTES: u64 = 1 << 20;
        let count = u64::try_from(run.threads).map_err(|_| Error::Workload)?;
        let mut pool = Pool::new(run.threads, worlds.len(), count.saturating_mul(BYTES))?;
        let jobs = worlds
            .iter()
            .map(|_| {
                let positions = self.plan.regions().flat_map(|region| region.chunks());
                Job::new(positions, BYTES)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let controls: Vec<_> = jobs.iter().map(Job::cancellation).collect();
        let mut checksums = vec![Checksum::default(); worlds.len()];
        let elapsed = run.progress.elapsed;
        let start = Instant::now();

        let report = pool.run(
            jobs,
            |_| {
                (
                    worlds.iter().map(Terrain::worker).collect::<Vec<_>>(),
                    Vec::with_capacity(5 * 98_304 + 64),
                )
            },
            |(workers, buffer), task| {
                if stop.cancelled() {
                    return Err(Error::Cancelled);
                }
                let seed = seeds[task.id.job];
                let position = [task.item.x, task.item.z];
                let chunk = workers[task.id.job]
                    .generate_terrain(position)
                    .map_err(|source| Error::Chunk {
                        seed,
                        position,
                        source,
                    })?;
                Ok(checksum(seed, &chunk, buffer))
            },
            |id, hash| {
                checksums[id.job].combine(hash);
                run.progress.completed += 1;
                run.progress.elapsed = elapsed + start.elapsed();
                progress(run.progress);
                if stop.cancelled() {
                    for control in &controls {
                        control.cancel();
                    }
                }
                Ok(())
            },
        )?;
        run.progress.elapsed = elapsed + start.elapsed();
        for job in report.jobs {
            match job.outcome {
                Outcome::Completed => {}
                Outcome::Failed(_, error) => return Err(error),
                Outcome::Cancelled => return Err(Error::Cancelled),
            }
        }
        run.checksums.extend(checksums);
        Ok(())
    }
}

impl Checksum {
    fn combine(&mut self, other: Self) {
        for (value, byte) in self.0.iter_mut().zip(other.0) {
            *value ^= byte;
        }
    }
}

fn checksum(seed: i64, chunk: &Chunk, buffer: &mut Vec<u8>) -> Checksum {
    buffer.clear();
    buffer.extend_from_slice(b"CrabGen/terrain/26.4/v1");
    buffer.extend_from_slice(&seed.to_le_bytes());
    for coordinate in chunk.position {
        buffer.extend_from_slice(&coordinate.to_le_bytes());
    }
    for ((block, biome), &update) in chunk.blocks.iter().zip(&chunk.biomes).zip(&chunk.updates) {
        buffer.extend_from_slice(&block.get().to_le_bytes());
        buffer.extend_from_slice(&biome.index().to_le_bytes());
        buffer.push(u8::from(update));
    }
    Checksum(Sha256::digest(buffer).into())
}
