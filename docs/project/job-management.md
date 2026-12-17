# Jobs, sessions and local control

**Design for 1.0.0.** The [current CLI](../user-guide/commands.md) offers
planning, inspection, single-save creation and [in-process batches](scheduler.md#concurrent-world-creation).
Each creation job currently covers one complete world with sequential
dimensions. Persistent job IDs, control across processes and the TOML
schema below remain planned.

## Submit work

A **world session** owns a save and its definition. A **job** owns one operation
on one selection in one dimension. A batch can create several worlds, group
dimension jobs under a world and observe a total across jobs. A display name
can change. Use stable IDs for controls, persisted state and logs.

Separate world identity from job settings. This proposed TOML example represents
two independent worlds and three jobs. Paths in a batch resolve relative to the
batch file. An interactive request resolves paths when submitted.

```toml
schema = 1

[resources]
threads = 16
memory = "12GiB"
max_concurrent_jobs = 3
write_concurrency = 2

[worlds.survival]
operation = "create"
version = "26.4"
path = "./survival"
seed = 12345
preset = "normal"
structures = true

[worlds.resources]
operation = "create"
version = "26.4"
path = "./resources"
seed = 67890
preset = "normal"
structures = true

[[jobs]]
name = "Survival surface"
world = "survival"
dimension = "overworld"
shape = "square"
side = 20000
center = [0, 0]
priority = "high"

[[jobs]]
name = "Survival Nether"
world = "survival"
dimension = "nether"
shape = "square"
side = 2500
center = [0, 0]
priority = "normal"

[[jobs]]
name = "Resource world"
world = "resources"
dimension = "overworld"
shape = "circle"
radius = 5000
center = [0, 0]
priority = "normal"
```

Validate the entire batch before creating any world. Reject duplicate IDs,
unknown keys, invalid shape arguments, conflicting destination aliases and
unavailable providers. Resolve random seeds once per world. Support existing
world entries that inherit saved settings. A second submission of a create
request must not overwrite an existing destination. Resume by job ID.

### User actions

These names are proposed command families. Implement vertical slices in the
library and CLI before exposing equivalent egui controls.

| Intent | Proposed CLI surface | Desktop behavior |
|---|---|---|
| Review | `plan`, `versions` | Show effective settings, counts, support and estimates |
| Submit | `generate`, `run <batch.toml>` | Create, save, duplicate and submit one or several jobs |
| Track | `jobs list`, `jobs status <id>` | List running, paused, queued and historical jobs with individual and total progress |
| Control | `jobs pause`, `jobs resume`, `jobs cancel` with ID or explicit all scope | Operate on a selection or all jobs. Explain what cancellation keeps. |
| Manage locally | Background start, attach, reload and orderly stop | Attach to local work, change resource defaults and choose whether closing leaves jobs running |
| Manage saves | `inspect`, `verify`, `trim`, `compact` | Show findings, preview mutations and confirm against the reviewed plan |
| Measure | `benchmark` | Run a local workload and report scope, duration and throughput |

Use the same typed requests, progress events and failure codes in each interface.
Validate a copied invocation by parsing it back and comparing resolved settings,
including paths with spaces, Unicode, negative coordinates and signed seeds.
Keep JSON seeds lossless across consumers, for example with decimal strings.

## State transitions

| From | Action or event | Required outcome |
|---|---|---|
| Queued | Slot and memory available | Preparing, then running after locked preflight |
| Queued | Pause | Paused without starting a writer |
| Preparing or running | Pause, graceful shutdown or low space | Pausing, stop dispatch, drain or discard uncommitted work safely, checkpoint, paused with reason |
| Paused | Resume | Resuming, reacquire ownership, reconcile inputs and commitments, queue or run |
| Running | Requested work exhausted | Finalizing, verify durable coverage, finish metadata and close, completed |
| Queued, preparing, running or paused | Cancel | Cancelling, stop scheduling, resolve pending transactions, keep committed output, cancelled |
| Any active state | Unrecoverable job error | Stop affected work, preserve last safe checkpoint, record failure and context |
| Interrupted process | Restart | Recover journals under lock, rebuild progress, remain paused unless safe automatic continuation was requested |

A pause request must be acknowledged as pending until it is durable. A
cancellation cannot interrupt publication halfway. Finish or restore that
transaction first. Reject controls that are too late or already terminal.
Repeated commands must not start duplicate work. Retain history on completion
or cancellation. A cancelled job cannot resume. A new job may fill its gaps.

Keep paused or failed partial creations clearly identified. Never label a
partial save ready for use. A completed dimension job does not imply the whole
world is ready while other jobs still hold the session.

## Ownership and fair scheduling

- `threads` limits CPU workers across the process. `max_concurrent_jobs`
  limits active jobs. For example, with `threads = 16` and
  `max_concurrent_jobs = 1`, one dimension job can use all 16 workers for
  [parallel chunk generation](generation-pipeline.md#parallel-generation-within-one-world)
  if its worker cap, ready tasks and memory allow. `write_concurrency`
  separately bounds simultaneous storage writes.
- One session initializes shared metadata and finalizes it once. Independent
  dimension jobs can overlap. Initially allow only one mutating job per
  dimension. That job can generate many chunks at once. A maintenance
  operation obtains exclusive world access. Queue or reject a conflicting
  operation with an actionable reason.
- One process-wide worker pool serves all jobs. A weighted ready queue favors
  higher priorities without starving smaller jobs. Work stealing respects
  memory permits, dependencies, per-job caps and cancellation. Reassign idle
  capacity as jobs drain. One job's failure cannot invalidate another world's
  checkpoint. Escalate shared storage failures to the affected sessions only.
- Set global memory, worker, concurrent-job and writer limits. Reserve scratch,
  caches, queued outputs and staging bytes before dispatch. Leave room for
  completion. Queue or explain jobs that cannot fit. Reduce future dispatch
  when limits shrink. Changing priority or limits must never change output.
- Keep templates separate from resolved jobs. Duplication creates a new job
  identity and revalidates the destination. Reload config and idle definitions
  without mutating active seeds, geometry or version fingerprints.

## Commit and recovery

[Group transactions](journal.md) implement staged trim and compaction for
one region across the three data stores. [Maintenance](maintenance.md) adds
multi-region previews and resumable recovery of committed work. A destructive
operation needs a new review after interruption. Generation checkpoints, metadata
updates and an enduring job catalog are separate work.

A checkpoint must identify the exact world, canonical paths,
version and data hashes, seed, effective settings, dimension, normalized
selection, generation/order revision, operation and prior save identities.
Store completed masks per region, durable transaction IDs, history and the
last error. Scope cache keys to those identities. A traversal cursor alone is
insufficient because parallel work completes out of order.

1. Validate writer ownership, destination identities and space. Stage terrain,
   entity, POI, external payload and metadata changes for a bounded group.
   Save old and new identities and enough data for restoration.
2. Make staged data and a prepared journal durable before replacing anything.
   Publish under exclusive ownership. Record progress across files so a crash
   at any boundary is distinguishable from a completed operation.
3. Verify the complete set, sync it and record a durable commit. Only now
   count requested chunks and advance the checkpoint. Clean obsolete copies
   after the checkpoint can be recovered. Preserve a recovery record if cleanup
   fails. Never assume a group of renames is one atomic operation.
4. On restart, take the same locks and inspect the journal before admitting
   writers. Restore the prior consistent set or finish a verifiable publication.
   Replay committed receipts exactly once. If identities conflict, stop and
   report the paths. Never overwrite external changes or silently repair damage.

Rebuild any lost dependency state from stable inputs or checkpoint it explicitly.
Skipping completed output must preserve incoming and outgoing cross-chunk
effects. Prove that stopping midway through a region and resuming yields the
same decoded result as an uninterrupted run. Recheck trim scope and confirmation
after changes. Never auto-start a new destructive request during recovery.

## Local control and reporting

Use a per-user background owner with a local-only endpoint. Windows named
pipes restricted to the current user and Linux Unix-domain sockets inside
a private runtime directory are candidates. Use safe Rust APIs. Check peer
access, restrict state files, bound message sizes and negotiate protocol
versions. A request carries an ID and operation. Control retries are idempotent.
Do not expose a network listener or execute shell strings.

A client receives a full snapshot followed by sequenced changes. Reconnect by
requesting another snapshot when a revision is missing. A client disconnect
does not cancel jobs. Closing a foreground UI must offer a clear shutdown or
background choice. A second owner must not assume a stale endpoint means the
world is unlocked.

For generation, let N be the exact requested count, S verified pre-existing
full chunks and C newly committed requested chunks. Display `(S + C) / N`
as coverage. Track dependency-only work separately. Aggregate by summing the
counts of included jobs, never averaging percentages. Label totals as job work
when selections overlap. Only publish completion after finalization. Show
unknown ETA until enough observations exist and zero remaining for all-skipped
jobs. Provide rate-limited text, silent progress and versioned JSON events.
Keep machine-readable output separate from diagnostics.
