# Performance and validation plan

**Prioritize player wait time and server tick impact during live exploration.**
For standalone jobs, measure time to a complete usable save under a bounded
resource budget. The [interpolation experiment](#interpolation-experiment)
measures one Rust stage. Full comparisons are pending.

## Live exploration

Use the [Rustolia test](testing.md#live-generation-in-rustolia) from the
first integrated stage. Repeat the same route through fresh terrain with
one player, two players approaching the same area and a distant teleport.
Pin the seed, settings, view and simulation distances, worker budget and
hardware. Use stock 26.3 as the reference. Run the route through previously
generated terrain separately to estimate the added tick cost of generation.

- Measure from the first ticket requesting a missing chunk until Rustolia
  activates it for play. Separate queue time, dependency waits, generation
  and region commit. Record client receipt separately.
- Report sample counts, median and 95th percentile for request latency and
  tick duration. Include the longest tick, peak queue depth and memory use.
  Count canceled, failed and merged requests separately.
- Record which stages CrabGen supplied and validate the resulting chunks.
  Report standalone throughput separately from the live results.

The remaining experiments and benchmark protocol cover standalone operation.

## Interpolation experiment

The [single-worker diagnostic](../../versions/java-26-4/examples/terrain_pass.rs)
times the [normal Overworld terrain](terrain-26.4.md) without carving,
structures or decoration. It computes and hashes complete block, biome
and update arrays for seed 12345, chunks 1008 through 1015 on both axes.
The 64 chunks run in ascending Z rows with X increasing within each row.
Build with the pinned release profile and a [prepared cache](version-data.md).

```sh
cargo run --locked --release -p crabgen-java-26-4 --example terrain_pass -- test/runs/data-dev/26.4
```

On Windows x86-64 with a Ryzen 7 5800X, 32 GiB RAM, Rust 1.100.1 and no
custom compiler flags, two alternating pairs of processes gave the following
times. Each ran a complete warm-up before its three reported trials. Setup,
registry loading, serialization and disk writes are excluded. Other development
tasks shared this machine. The timed interval includes the output hash.

| Run order | Interpolation | Seconds for 64 chunks |
|---|---|---|
| 1 | Cached vertical cell | 1.8381, 1.9055, 1.8152 |
| 2 | Original | 3.6817, 3.5686, 3.6544 |
| 3 | Cached vertical cell | 1.6575, 1.6481, 1.7085 |
| 4 | Original | 3.6156, 4.1330, 3.8154 |

The median fell from 3.6680 to 1.7619 seconds for this workload, a factor
of 2.08. To reproduce the original, run the same example against the
provider and worldgen code at `0ff8a68`. Both produced the same local
diagnostic hash on every trial. That hash is toolchain dependent. Independent
checks compare the [raw density bits](density-26.4.md) and every sampled
[state ID and update flag](terrain-26.4.md) with vanilla.

The worker previously fetched eight corners and combined X and Z for every
block. It now caches the two horizontal results as a base and rounded Y step
for a single cell per graph node. Subsequent samples in that cell reuse both.
The scalar sampler allocates no lines. A separate Windows peak working set
check observed about 84 MiB for each executable including setup. Process
peaks include the local data cache and do not isolate the small per-worker
increase. No terrain is persisted in these measurements.

## Workloads

Use square selections with a full side in blocks. Larger workloads below are
centered at (0, 0). Report dimensions separately. Reproduce the original
[26.4 vanilla pilot](vanilla-26.4.md) away from spawn with seed 12345.

| Side | Requested chunks | Purpose |
|---:|---:|---|
| 512 | 1,024 | One region, four-region crossing and the off-spawn pilot as separate cases |
| 2,048 | 16,384 | Fast scaling and resource checks |
| 5,000 | 98,596 | Sustained generation and storage profiles |
| 10,000 | 391,876 | Standard release comparison |
| 20,000 | 1,562,500 | Long run, backpressure and resume |
| 50,000 | 9,771,876 | Optional stress run after a disk and time estimate |

For repeatable comparisons pin the seed list, version, preset, structures,
dimension, vanilla save layout, selection, traversal revision, compression, build
flags, worker and memory limits, storage device and machine. Include a
mixed workload with two different saves and a second dimension of one save.
Run the same jobs individually to detect cross-job interference.

## Single-world scaling

Measure J5 with **one job in one dimension**. Start with the 512-block
square at (256, 256) for one region and at (0, 0) for four regions. Repeat
with the 2,048- and 10,000-block squares for sustained work. Keep settings,
memory, writer limits and storage fixed. Vary only CPU workers from one to
two, four and successive powers of two up to the available CPU count. Include
the available maximum if it falls between steps.

Use the [benchmark protocol](#benchmark-protocol) at each worker count.
Compare decoded output with the one-worker run before reporting speedup.
Report median generation time and end-to-end time separately. For each,
divide the one-worker median by the N-worker median to obtain speedup.
Record peak simultaneous generation workers on the same job, CPU utilization,
ready-queue depth, memory pressure and time waiting on neighbors or writers.
Report slowdowns too. Keep these results separate from aggregate throughput
across worlds and from the stock vanilla comparison.

## Why start with Hilbert order

The preliminary **synthetic** cache exercise measured reuse potential only.
With an 8,192-entry least-recently-used cache, the following counts represent
misses for intermediate chunk positions.

| Square side | Row scan | Alternating rows | Region Hilbert |
|---:|---:|---:|---:|
| 5,000 | 112,572 | 107,928 | 105,184 |
| 10,000 | 444,780 | 435,024 | 417,516 |
| 20,000 | 1,768,140 | 1,744,640 | 1,664,480 |

To reproduce the model, start with an empty cache for each workload and order.
Clip each 32 × 32 region to the chunk selection. Extend that rectangle by two
chunks on each edge for the model, then touch positions in ascending Z rows
and ascending X within each row. Key by absolute chunk coordinates. Promote
hits and evict the least recent position on overflow. Compare ascending region
rows, reversing X on alternate rows, and the
[Hilbert traversal](generation-pipeline.md#one-traversal-for-100).
Use the standard discrete Hilbert distance-to-coordinate mapping with X and
Z as the two axes and a power-of-two enclosing square.

At side 5,000 with 16,384 entries, alternating rows had 103,320 misses and
Hilbert had 103,916. No ordering won every case. The two-chunk assumption,
uniform entries and serial accesses are simplifications. Do not translate
these counts into runtime speedups or add alternate production patterns for
this comparison.

## Benchmark protocol

1. Use the matching stock Java release as the only generation baseline.
   Keep the [26.4 controller](testing.md) results separate from 26.3.
   Use frozen trials for generation diagnostics and normal trials for
   end-to-end timing. Keep save reload tests outside the timed runs.
2. Run a warm-up separately. Alternate implementations, use fresh directories
   and repeat the timed case at least three times. Record raw times, median,
   range and any invalid trials. Document cache conditions, background load,
   CPU availability, RAM, disk, OS, Rust settings and JVM flags.
3. Measure process launch through verified save completion and clean exit.
   Separately report startup, generation, serialization, flush and independent
   audit time where observable. Vanilla command polling and surrounding work
   are real costs in that workflow. Do not call elapsed console time isolated
   generator time. Distinguish heap caps, managed memory budgets and process RSS.
4. Count only requested, newly completed and durably saved chunks in generation
   throughput. Report pre-existing, skipped, bootstrap, dependency and extra
   persisted chunks separately. For a fresh job, report total requested coverage
   per wall second as well. Record what spawn preparation completed before timing.
5. Independently inspect every requested coordinate. Reject incomplete saves,
   wrong versions, incompatible settings or invalid comparison scopes. Record
   parity findings with speed results. Never rank a run that failed validation.

## Measurements and failure tests

| Question | Evidence to record |
|---|---|
| Does CPU scaling help? | [Single-world scaling](#single-world-scaling) by worker count, including stage costs and queue stalls. |
| Does reuse help? | Terrain requests versus unique volumes, cache hits, eviction and recomputation, active tiles and boundary work. |
| Is memory bounded? | Reserved versus observed bytes, process peak RSS, in-flight tasks, queue high-water marks and a long run under a tight budget. |
| Can storage keep up? | Compressed bytes per chunk, bytes written, compression time, writer concurrency, staging peak, flush latency and backpressure. |
| Are jobs fair? | Per-job and total committed throughput, wait time, priority changes, cancellation latency and whether lower priorities advance. |
| Is recovery reliable? | Low-space pause, write failure and forced termination while staging, publishing and checkpointing. Verify restored data and compare to a clean run. |

Run Windows and Linux x86-64 release builds. Include a headless machine without
a display. Check debug versus release and both platforms using normalized
chunk data. Retain summary files under `test/results/` and full local artifacts
under `test/runs/`. Publish the procedure and limitations alongside each claim.
Establish regression thresholds only after a stable measured baseline exists.
