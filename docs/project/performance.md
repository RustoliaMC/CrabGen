# Performance and validation plan

**Release objective.** Improve the time to a complete, usable save under a
bounded resource budget. A fast partial terrain pass cannot qualify the full
generator. There is no measured Rust world-generation speedup yet.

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

1. Use the [stock 26.4 Python controller](testing.md) as the only generation
   baseline. Use frozen trials for generation diagnostics and normal trials for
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
