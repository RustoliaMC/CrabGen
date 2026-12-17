# Shared CPU scheduling

The [scheduler](../../crates/crabgen-scheduler/src/lib.rs) runs independent
ready tasks in one bounded group of Rust threads. The application supplies
one stream per job and owns a single `Pool`. A run borrows that pool
exclusively. Worker threads are created once for the run and joined before
return. The current ready streams are fixed at submission time.

## How a run works

- The coordinator admits up to the active-job limit in submission order.
  Each active job gets its configured number of starts per turn. A job at
  its worker cap yields to others. Jobs with exhausted streams drain their
  in-flight tasks before the next job enters.
- Each job declares a positive transient byte reservation per task. An
  oversized request fails before any input is read. When the next job needs
  more than the available memory, existing tasks drain. A stream of smaller
  tasks cannot permanently consume that job's share.
- Each worker has one inbox. It can have at most one outstanding result.
  Until the coordinator finishes consuming it, that worker stays unavailable
  and the reservation stays charged. This limits queued chunks under a slow
  consumer. The process budget must separately cover the registry, worker
  scratch, retained outputs and downstream storage queues.
- Each input has a job index and a per-job sequence number. Workers build
  independent scratch on their own threads. Consumers observe completion
  order. Avoid using completion order to resolve feature conflicts or assign
  random draws. The CPU scheduler assumes the supplied tasks are independent.
- The job's cancellation signal is shared by its tasks. Stop at cooperative
  boundaries, refrain from scheduling new work and discard outstanding
  results for a cancelled job. An operation or delivery error cancels that
  job's remaining work and preserves its first failure. Other jobs continue.
  A thread launch failure or panic ends the pool run.
- A delivered result was accepted by the application. Only the owning
  [world session](job-management.md#commit-and-recovery) can count it as
  durably stored. The pool supplies no recovery log or save transaction.

## Evidence

[Pool tests](../../crates/crabgen-scheduler/tests/pool.rs) use barriers to
prove concurrent execution without timing assumptions. They also cover
weighted dispatch, memory pressure, per-job caps, cancellation in flight,
empty and queued jobs, task and consumer failures and unexpected worker exit.

The [parallel terrain example](../../examples/parallel_terrain.rs) runs the
same 26.4 [terrain pass](terrain-26.4.md) for a single job and two concurrent
worlds. It uses [region traversal](traversal.md) and one worker-local sampler
per world. It retains a serial copy of all three decoded arrays for each chunk
and compares them cell by cell after parallel generation. Mismatches, duplicate
coordinates and missing chunks fail the check. The diagnostic needs about
500 MiB for the reference per 512-block square, plus registry and worker state.
This retention is only for comparison.

After [preparing the cache with reports](version-data.md), run

```sh
cargo run --locked --release --example parallel_terrain -- test/runs/data-dev/26.4 --case region --workers 2,4
cargo run --locked --release --example parallel_terrain -- test/runs/data-dev/26.4 --case mixed --workers 2,4
```

The region test uses seed 12345 centered at (256, 256). The mixed test uses
the [two squares](terrain-26.4.md#two-complete-squares) centered at (16384, 16384)
and (0, 0). Each row below represents one Windows x86-64 run. The peak column
counts workers inside generation calls. The two job peaks need not occur at
the same time.

| Case | Workers | Chunks | Peak overall | Per-job peaks | Observed jobs overlapping | Decoded differences |
|---|---:|---:|---:|---|---|---:|
| One region | 1 | 1,024 | 1 | 1 | One job | Reference |
| One region | 2 | 1,024 | 2 | 2 | One job | 0 |
| One region | 4 | 1,024 | 4 | 4 | One job | 0 |
| Mixed | 1 | 2,048 | 1 | 1 and 1 | No | Reference |
| Mixed | 2 | 2,048 | 2 | 2 and 2 | Yes | 0 |
| Mixed | 4 | 2,048 | 4 | 3 and 3 | Yes | 0 |

These runs check overlap and equality. They exclude structure effects,
decoration, disk writes, pause and resume. They do not satisfy the full
[scaling protocol](performance.md#single-world-scaling). The application
still needs dependency scheduling, durable checkpoints, background control,
and a complete resource budget across generation and storage.

## Terrain benchmark

The [benchmark request](../../crates/crabgen-app/src/benchmark.rs) drives a bounded stream of
normal Overworld chunks for each resolved seed. It keeps at most four worlds
resident and starts a fresh worker pool for the next group once the previous
one has joined. A worker holds a sampler per resident world and a reusable
hash buffer. A 1 MiB reservation covers a chunk's raw arrays and hash input.
It excludes registry data, per-world samplers and other working memory.
Setup includes local data validation, world construction and cleanup.
The timed generation stage includes worker setup, the terrain pass, hashing,
progress callbacks and worker shutdown.

Each chunk contributes a SHA-256 digest of the ASCII prefix
`CrabGen/terrain/26.4/v1`, the signed 64-bit seed, signed 32-bit chunk X
and Z, then the 98,304 cells in X-fastest, Z, Y order. Each cell supplies a
16-bit state ID, a 16-bit local biome index and a one-byte update flag
(`0` or `1`). All numbers are little-endian. XOR combines the hashes within
each world independent of task completion order. This diagnostic depends on
local registry numbering. Use the decoded array tests for parity claims.

Run the [CLI examples](../user-guide/commands.md#benchmark) after preparing
the 26.4 cache with reports. The [opt-in test](../../tests/benchmark.rs)
also runs with extreme and duplicate seeds, a second group of worlds and
cancellation during generation.

```powershell
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked --test benchmark -- --include-ignored
```

On Windows x86-64 the 512-block pilot square at (16384, 16384), seed 12345,
gave the following checksum with both one and four workers.

```text
c583cf4eed1853ba8b9a6a4cebb898f8e4abef55e9a31cf2e4be9400faeb7cc5
```

## Concurrent world creation

The [batch request](../../crates/crabgen-app/src/create/batch.rs) shares a different scheduling
unit from the in-memory benchmark above. Each job owns a world from
reservation through publication, including its ordered dimension passes.
The [team](../../crates/crabgen-scheduler/src/team.rs) uses the safe scoped
task API from `rayon-core` 1.13.0. This MIT/Apache-2.0 Rust dependency adds
Crossbeam work stealing. No first-party unsafe code, native build tool or
process-global pool is needed. The work-stealing and synchronization
implementations have internal unsafe code. CrabGen submits scoped closures
and keeps borrowed inputs alive until all jobs join.

- One coordinator checks all bounds, destinations and cache fingerprints.
  A verified cache is shared immutably. Exclusive directory creation at
  dispatch also closes races with other creators.
- Each job requests 512 MiB for setup and retained scratch, 32 MiB per
  allowed worker and 1 MiB per prepared chunk in every requested
  dimension. A target of W × H chunks prepares (W + 6) × (H + 6)
  chunks. These are admission estimates for the bounded prototype.
  Neither the heap nor the OS working set is capped. The coordinator
  admits in order up to the smaller of the shared workers and job slots
  while the sum of reservations fits. It releases each job's reservation
  after that job has returned.
- Each parallel phase splits a bounded input list among at most the
  world's worker limit. Workers take the next index under a short queue
  lock, release it before computing and restore input order before any
  conflicting placement. Local scratch stays on one worker. No world
  creates a second pool. Decoration within a world remains serial.
- Only the final storage section takes a writer permit. Staging,
  verification and publication do no recursive scheduling. The permit
  counter lock is released before doing I/O. A bounded event channel
  delivers phase and terminal events. The coordinator never takes a
  writer permit. A progress observer must return without waiting for
  other events on that coordinator.
- Jobs retain independent cancellation signals. The final report is
  ordered by submission even when later jobs finish first. A published
  world remains committed after late cancellation or a sibling failure.
  The desktop holds the latest state for each job. Neither interface
  currently persists its queue or supports reattaching to a running job.

### Reproduce the two-world check

Run the [batch example](../user-guide/commands.md#batch) on fresh paths.
For comparison run the same two `create` entries individually in new
directories. On Windows x86-64 with three workers and two per-world caps
of two, the two terrain stages overlapped. The seed 12345 job verified
384 full chunks across all dimensions. The seed 0 Superflat job verified
144. The resulting 22 and 6 files respectively matched the earlier
individual saves byte for byte. In a second batch a 16-block normal
square at (16384, 16384) with seed zero excluded its default spawn.
That job removed its empty reservation. The other 64-block Superflat job
published all 16 targets and the command reported one success and exited 1.

Run the synthetic overlap, fault and admission tests without any game data.
The opt-in test adds a queued cancellation and compares both successful
worlds with fresh single-worker runs.

```powershell
cargo test --locked -p crabgen-scheduler --test team
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked -p crabgen-app --lib create::tests::batch_isolates -- --include-ignored
```
