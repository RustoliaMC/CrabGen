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
