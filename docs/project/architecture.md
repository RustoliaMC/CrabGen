# CrabGen 1.0.0 architecture

**Target design for the [1.0.0 specification](specification-1.0.md).**
CrabGen supplies one in-memory world generation library to Rustolia and the
standalone application. Develop the [public integration contract](integration-contract.md)
and same-release vanilla parity concurrently around Rustolia's live Java 26.3
requests. Preserve the workspace, CLI, egui application, 26.4 provider and
regressions. See [current components](README.md) and the
[migration order](roadmap.md#migration-order) before moving code.

## Execution model

A host owns the world and decides which chunks need work. The engine exposes
generation stages and their dependencies. The selected provider implements
the matching stock Java behavior. Neither host can select different generation
rules for the same release. Follow the [vanilla correctness policy](specification-1.0.md#generation-correctness)
for both live and offline results.

### Public integration boundary (G4)

The [integration contract](integration-contract.md) is the single public
specification for `crabgen-engine`. The [engine guide](engine.md) provides
setup and calling examples. [C01–C07](roadmap.md#public-integration-contract)
track the work to establish and test these guarantees. The following is the
target boundary. Check the contract for currently supported operations.

| Owner | Responsibilities |
|---|---|
| CrabGen | Validate provider data and registries. Describe dependencies and implement generation, including structure planning and placement, biomes, terrain, decoration, initial lighting, spawn, population, initial entity data, generation postprocessing and finalization. Return ordered changes and pending work. |
| Rustolia | Translate host registry IDs. Manage tickets, priorities, scheduling, worker budgets, concurrency and region ownership. Apply plugin callbacks and modifications, activate entities, run simulation, send network updates and persist the live world. |

During migration, record the actual implementation of each operation. Keep
one owner for each effect. For example, CrabGen supplies initial entity data
and tick requests. Rustolia creates live entities and schedules the ticks.
Check vanilla output before plugin modifications.

Separate three questions in the public API.

1. **What does the release require?** `Profile`, `Stage` and `Step` describe
   the generation graph, including stages still awaiting implementation.
2. **What can this world execute?** Query the bound world with typed settings
   before scheduling. Distinguish executable, partial and unsupported operations.
   Report restrictions on dimensions, presets, structure settings and input
   history. Reject unsupported requests without silent fallback.
3. **What can the host commit?** Typed stage calls borrow validated inputs
   for a documented lifetime and return private results synchronously.
   Declare coordinate units, buffer layout, required neighbors, read and
   write limits, order and completion conditions for each operation. The
   caller validates the entire result against current demand and ownership
   before publication.

### Rustolia

Start with a player moving into an ungenerated normal Overworld chunk.
The first [live test](testing.md#live-generation-in-rustolia) uses CrabGen
for verified terrain and Rustolia for the remaining stages. Assign each
stage to one implementation. Compare candidates on isolated inputs before
switching ownership. The server still controls when a chunk becomes playable.

1. Rustolia translates player movement, portals and other tickets into
   requested chunk statuses. It checks existing terrain first, coalesces
   overlapping requests and schedules missing dependencies. Track demand
   from all tickets so one player leaving cannot cancel another's request.
2. Rustolia bounds queued and running work. A host worker runs a ready stage
   with access to the required neighbors. Keep generation and dependency
   waits off the tick path. The engine never waits for another ticket or
   starts a nested worker pool.
3. The owning region rechecks demand, holder identity, input revisions and
   requested status across the full affected set. Discard obsolete work.
   Commit all changes atomically, including neighbor mutations, structure
   progress, ordered marks, ticks and entity requests. Advance status once.
   Preserve plugin callback ordering in the host. Capture the unmodified
   result for parity tests before applying plugin changes.
4. Rustolia instantiates residents, activates pending work, sends chunks to
   players and persists the live world. It owns later light changes, mob AI
   and simulation. Coordinate retirement of the verified duplicate path
   with maintainers, including any second population pass.

For example, when two players approach the same new chunk, one terrain
result can satisfy both. If the chunk unloads and a new holder takes its
place before the worker finishes, the old result cannot modify that holder.
Coordinate all affected neighbors before publishing cross-chunk changes.
On cancellation or a typed error, discard the uncommitted result. Retry
only from a revalidated snapshot. A waiter can withdraw its demand while
other callers continue using the same work. A running synchronous call may
finish after cancellation. Its completion alone cannot authorize publication.

### Standalone application

One process owns the offline jobs, sessions, scheduler and writers. The CLI
and desktop can run a foreground job or attach to a local background owner.
Only operate on new or stopped saves. Never attach an offline writer to a
running Rustolia world.

1. CLI arguments, egui controls and batch files produce the same typed request.
   Preserve paths, signed seeds, units and which values were omitted. Parse and
   validate once in the application layer. Shell escaping is a display concern.
2. Resolve the version implementation, vanilla save path, world settings and
   selection. Inspect first, without changing files. Produce a plan containing
   effective values, expected input identities, work counts and warnings.
3. On submission, reserve the destination and acquire the necessary locks.
   Recheck the plan against current state. Bind an immutable job specification to
   a world session. Persist its identity and resolved seed before starting work.
4. Schedule ready chunk stages from the same job in parallel, even within
   one region. A single world can use the entire process-wide CPU pool within
   its limits. When several jobs run, share the pool across them using the
   [same scheduler](generation-pipeline.md#parallel-generation-within-one-world).
5. Send finalized chunk bundles through bounded encoding and write queues. The
   world session coordinates related stores and metadata. A durable commit
   advances the checkpoint and progress.
6. Publish snapshots and state changes to local clients. On completion, verify
   coverage and metadata, flush and close, then publish a final result.

Read-only operations stop at their inspection or planning boundary. A trim or
compaction request takes the maintenance path through the world session and
journal. It never enters terrain generation.

## Workspace boundaries

Keep the existing Cargo workspace, with shared crates in `crates/` and
release providers in `versions/`. Rustolia remains a separate repository
and depends on the library at a pinned revision. The following arrows
show the target dependencies for both consumers.

```text
crabgen-cli ─┐
             ├─► crabgen-app ─┬─► crabgen-scheduler
crabgen-gui ─┘                ├─► crabgen-anvil
                              ├─► crabgen-nbt
                              └─► crabgen-engine ─► selected Java provider
                                      ▲
Rustolia ─────────────────────────────┘
```

| Target package | Responsibility |
|---|---|
| `crabgen-worldgen` | Shared types, stage contracts, random sources, noise, climate and other algorithms verified across releases. Keep inner loops concrete. |
| `crabgen-data` | Verified version data and registry lookups. Keep fingerprints and IDs bound to their release. |
| `crabgen-java-26-3`, `crabgen-java-26-4` | Implement the shared contracts. Own version rules, stage dependencies, generation settings, state mappings and version-specific codecs. |
| `crabgen-engine` | Public in-memory API. Bind a provider once per world, expose requirements, validate inputs, run individual stages and return results and typed errors. |
| `crabgen-scheduler` | Offline worker budget, queues, cancellation and resource limits. Rustolia supplies its own scheduler. |
| `crabgen-nbt`, `crabgen-anvil` | Independent NBT and region-file libraries. Raw Anvil access works without a generator or NBT decoding. |
| `crabgen-app` | Offline requests, planning, selection, traversal, job control, save sessions, codecs for storage, recovery, progress and local IPC. |
| `crabgen-cli`, `crabgen-gui` | Separate clients of the application API. The CLI owns argument parsing and exit codes. The GUI owns egui and calls the app directly. Share command rendering without launching a subprocess. |

The engine depends on enabled providers. Providers use shared contracts
from `crabgen-worldgen`, version data from `crabgen-data` and NBT types
from `crabgen-nbt`. They never import the engine, either host or its
scheduler. Keep Clap, egui, file dialogs, Anvil I/O and offline job
management out of the engine dependency graph. NBT payloads can represent block entities and
structures without encoding a whole chunk for transfer. Verify separate
consumer builds for the engine and [Anvil library](anvil-library.md#independent-distribution).

### Application packages

The [root package](../../Cargo.toml) keeps both launch commands and
[re-exports the app API](../../src/lib.rs) for existing callers of
`crabgen::ChunkPlan` and the other offline modules. Put shared validation,
defaults and job behavior in [the app](../../crates/crabgen-app/src/action.rs).
Its [command renderer](../../crates/crabgen-app/src/command.rs) converts a
resolved request to arguments or a quoted PowerShell or POSIX command.

The [CLI](../../crates/crabgen-cli/src/lib.rs) parses arguments with Clap.
The [desktop](../../crates/crabgen-gui/src/lib.rs) sends the same requests
directly and uses the CLI parser only in tests. The `gui` feature enables
eframe and native file dialogs. See [the consumer checks](testing.md#desktop-checks)
for the build boundaries.

The offline app currently calls the [26.4 provider](../../versions/java-26-4/src/lib.rs)
directly. Routing those stages through the [engine](engine.md) in the
diagram above remains part of the migration. Rustolia uses the engine
without pulling in any application package.

## Shared contracts

| Contract | Required information and ownership |
|---|---|
| World definition | Host world identity, exact provider and registry fingerprint, dimension, preset, effective seed and settings. Bind immutable inputs once. Keep worker scratch reusable and scoped to that binding. |
| Stage descriptor | Target status, required prior statuses by distance, read and write sets, resource estimate, ordering constraints and completion conditions. |
| Stage request | Target coordinates, current state, required neighbors, structure progress and generation context such as difficulty, clocks and border. The host guarantees exclusive access to writable state. |
| Stage result | New status, changed chunks including neighbors, structures, blocks, biomes, heightmaps, light, postprocessing, ticks, block entities, point-of-interest (POI) changes and initial entity requests as applicable. Report world spawn separately. |
| Offline selection | Shape, units, anchor, dimension, extents and geometry revision. Supply membership, counts and region masks independently of traversal. |
| Offline job | Stable ID, operation, version, world reference, selection, immutable generation inputs, generation revision and checkpoint. Scheduling limits and priorities can change independently. |
| Offline session | Exclusive writer ownership, verified roots, codecs, shared metadata, coordinated storage and recovery. |
| Offline commit | Bundle terrain, entity, POI and sidecar changes with prior identities. Advance durable counters using idempotent receipts with transaction ID, world identity, written chunks, new identities and checkpoint revision. |
| Progress snapshot | Job ID, revision, state, committed and skipped counts, totals, active coordinates, resource use, estimates and diagnostic context. |

The host must map registry states by name and properties before using a
numeric ID from another representation. Define coordinate units, vertical
bounds and buffer strides explicitly. For example, the [shared terrain buffer](../../crates/crabgen-worldgen/src/terrain.rs)
stores X fastest while Rustolia's carved terrain stores Y fastest. Test
asymmetric positions, negative coordinates, biome resolution and update
flags across the adapter. Never assume raw arrays are interchangeable.

## Generation, persistence and scheduling

### Version boundaries

The 26.3 stage sequence is `empty` → `structure_starts` →
`structure_references` → `biomes` → `terrain` → `features` →
`initialize_light` → `light` → `spawn` → `full`.
The [26.4 graph](chunk-dependencies.md) includes a separate
`noise_biomes` stage before `biomes`. Derive dependency distances and
partial-save rules per provider. Reject incompatible inputs before
mutation. Share algorithms only where same-version comparisons justify
reuse. Avoid cloning the entire provider or branching per block on version.

The shared [Overworld terrain code](../../crates/crabgen-worldgen/src/terrain.rs)
takes its noise graph and material rules from the [bound cache](version-data.md).
Java 26.3 supplies horizontal and vertical cell sizes in an `interpolated`
node and a default solid block in noise settings. Java 26.4 uses per-axis
`upscale` nodes and a final material rule. Resolve these layout differences
once when compiling the rules. The [26.4 entry point](../../versions/java-26-4/src/terrain.rs)
rejects a cache from another release. The shared sampler alone is insufficient
to identify a version or advance a chunk status.

### Overlapping work

The [26.4 decoration code](../../versions/java-26-4/src/neighborhood.rs)
already applies one source to a mutable 3×3 window. Carry structure
progress and the effects of earlier sources across calls. For a tree
crossing from A into B, the next placement must see the leaves already
written to B. Computing both targets from independent pristine copies can
lose that history. Test A then B and B then A against the corresponding
stock orders. Never force the two orders to yield the same world.

The [26.3 feature plan](engine.md#ordered-feature-windows) stages
structure-free windows in caller order and exposes disjoint windows
together. It covers one execution. Carry unfinished borders and any
shared start mutations into dependent requests.

Execute independent work in parallel. Coordinate overlapping writes through
the host using the provider's dependencies. On failure or cancellation,
discard uncommitted mutations and affected structure progress together.
An obsolete request must not advance status or register duplicate effects
when retried. A completed stage, an activated chunk and a durable save are
three separate events.

### Offline persistence

The application uses [Hilbert traversal](generation-pipeline.md) to prioritize
regions. It preserves dependency state across batch boundaries and resume.
It encodes completed and supported partial records in the provider's native
vanilla layout and publishes them through the save session. A
[future export](version-support.md#deferred-exports) operates on a completed
save. Live integration never requires a save conversion.

## Integrity boundaries

- Validate a plan again after locking. Detect path aliases, changed metadata,
  symlink or junction redirection, jobs using the same files, and active servers.
  Fail closed if a safe writer lock cannot be established. Inspect and verify
  never create missing directories or recover files implicitly.
- Lock in a stable order across multiple roots, dimensions and region keys.
  Hold application lock guards briefly. One writer owns each physical file.
  Avoid waiting for CPU work while holding a lock needed by that work.
- Reserve space and memory before accepting a batch. A bounded pipeline must
  always leave capacity to finish and commit work already in flight. Apply
  backpressure from storage through scheduling to planning.
- Keep save data, private job state and disposable scratch data distinct.
  A complete save must open in vanilla without CrabGen-specific markers.
  Preserve unrecognized data when round-tripping supported formats.
- Classify errors as invalid input, unsupported capability, ownership conflict,
  recoverable resource pressure, corruption or internal failure. Preserve the
  source error, operation, job, dimension, coordinate and path as applicable.
  Isolate unrelated jobs. Stop affected writers on an uncertain commit.

The [Anvil library](anvil-library.md) owns physical file integrity.
[Job management](job-management.md) owns resume and coordinated commits across
files. [Performance](performance.md) defines the evidence required for changes.

## Build and distribution

Ship the engine as a Rust library and the standalone application as a
headless CLI and an optional desktop build for Windows and Linux x86-64.
Build without a Minecraft installation or Java. Check the library and CLI
dependency graphs independently from an all-features build. Only the GUI
needs eframe, native dialogs, clipboard and windowing dependencies. Preserve
Linux X11 and Wayland support and use safe Rust APIs for platform services.

Use [GPL-3.0-only](../../LICENSE) across all first-party packages, including
the [independently distributed Anvil library](anvil-library.md#independent-distribution).
Inherit the license from the workspace. Apply the same policy to tools,
tests, documentation and other original material covered by the
[project license](../../README.md#license). Preserve third-party notices.
Reference JARs, generated worlds and decompiled material stay outside Git.
The Python controller and comparator are development tools only.
