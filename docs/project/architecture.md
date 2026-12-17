# CrabGen 1.0.0 architecture

**Target design.** See [current components](README.md) for implementation status.
The [specification](specification-1.0.md) defines behavior. The module names
below describe boundaries. Introduce packages as each boundary gains an
independent build, reuse or testing need.

## Execution model

One application process owns the job manager, world sessions, generation
scheduler and storage writers. A local client can attach to a background owner.
A foreground CLI or desktop instance can own jobs in-process. Neither case
spawns a Minecraft server per job.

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

The first [experimental fresh-save path](creation.md) uses an exclusive
directory reservation with staged publication. It runs one bounded area
at a time. Multi-job persistence and resume remain planned.

## Workspace boundaries

| Proposed component | Owns | Permitted dependencies inside CrabGen |
|---|---|---|
| `crabgen-core` | Domain types, checked units, IDs, selection and shared error vocabulary | No application or version code |
| `crabgen-nbt` | Bounded binary tag parsing and encoding | Standalone |
| `crabgen-anvil` | Region files, slot indexing, compressed records, sidecars and file-level recovery | Standalone, optional independently distributable NBT adapter |
| `crabgen-world` | Save sessions, dimension paths, version-neutral chunk model, storage transactions and codec interfaces | Core, NBT, Anvil |
| `crabgen-worldgen` | Random sources, math, shared algorithms, stage contracts and generation data types | Core and neutral world types |
| `crabgen-data` | Immutable offline inputs and block state registry | Standalone |
| `versions/java-26-4` | Registry profile, [seeded density and biome evaluation](density-26.4.md), stage descriptors, settings, chunk and world codecs | Core, world, worldgen, data, NBT |
| `crabgen-scheduler` | Readiness, traversal, priorities, resource permits and cancellation | Core and version-neutral stage contracts |
| `crabgen-engine` | Requests, job persistence, world ownership, local IPC, progress and failure handling | Core, world, worldgen, scheduler and injected version registry |
| `crabgen-cli`, `crabgen-gui` | Input, presentation, command formatting and local client controls | Application API, egui only in the GUI |
| `crabgen` binary | Select compiled versions and interfaces, wire services, set process exit status | Engine, interfaces and selected version crates |

Keep dependency arrows one-way. Version implementations implement interfaces
owned by shared layers. The executable registers implementations at startup.
If a shared type causes a cycle, move that type into the smallest neutral module.
The Anvil package must compile for a third-party consumer without CrabGen's
application crates. Test this with a separate consumer of the packaged crate.

The [shared action API](../../src/action.rs) currently lives in the root library.
The [CLI parser](../../src/cli.rs) and [desktop](../../src/bin/crabgen-gui/main.rs)
are thin clients. Each accepts one foreground action at a time.

The [Anvil](../../crates/crabgen-anvil/README.md), [NBT](../../crates/crabgen-nbt/README.md)
and [generation primitives](../../crates/crabgen-worldgen/README.md) packages
now exist. The remaining boundaries are proposed.

The current `src/lib.rs` and `src/main.rs` remain the entry points until moving
them serves a milestone. Preserve `ChunkPlan::square` behavior and the existing
CLI while extracting the selection domain. Use workspace lint inheritance,
stable Rust 2024, safe first-party code and the [engineering standards](../../AGENTS.md).

## Shared contracts

| Contract | Required information and ownership |
|---|---|
| World definition | Canonical save identity, exact game version, effective seed, preset, registry fingerprint and world settings. One authoritative definition per session. |
| Selection | Dimension, shape, units, anchor, extents, geometry revision and bounds. Provides membership, exact count and region masks independently of traversal. |
| Job specification | Stable ID, operation, world reference, selection, ordering policy revision and immutable output-affecting options. Scheduling limits and priority are adjustable separately. |
| World session | Holds exclusive writer ownership, verified roots, codecs, immutable settings, shared inputs and transaction coordination. Manages shared world metadata once. |
| Stage descriptor | Required prior states by distance, actual read/write footprint, resource estimate, output state and deterministic conflict rule. |
| Chunk bundle | Dimension and absolute chunk position, completion status, terrain, entity and POI changes, sidecar intent and expected prior identity. Distinguish unchanged, replace and remove. |
| Commit receipt | Transaction ID, world identity, durable chunk set, output identities and checkpoint revision. Idempotent on replay. |
| Progress snapshot | Job ID, revision, state, committed and skipped counts, totals, active coordinates, resource use, estimates and diagnostic context. |

Use concrete Rust data structures in hot loops. Select a provider once during
world setup. A coarse interface per version or stage is appropriate. Avoid
virtual calls per noise sample or per block.

## Generation, persistence and scheduling

1. **Game version** supplies 26.4 generation semantics and codecs. A later
   version can reuse unchanged components and supply a different stage graph.
2. **Vanilla storage** maps logical metadata and dimensions to the native
   layout for that version. Write the world directly to the destination.
   Keep path handling and file transactions outside terrain generation.
3. **Work ordering** prioritizes regions with a single Hilbert traversal.
   The version's required ordering of conflicting features remains fixed
   regardless of which ready task a worker takes.

If a [future export](version-support.md#deferred-exports) requires conversion,
operate on a completed save. Export choices must never affect generation,
seed derivation or the [generation pipeline](generation-pipeline.md).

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

Ship a headless CLI and a desktop build containing the same CLI and optional
egui interface for Windows x86-64 and Linux x86-64. Build both without
requiring a Minecraft installation or Java. Validate the headless dependency
graph excludes GUI crates. The 26.4 profile is compiled in. The opt-in
`gui` feature adds `crabgen-gui` alongside `crabgen`. It uses eframe's glow
renderer, built-in fonts and clipboard integration, plus native folder
dialogs through rfd. The Linux build enables X11 and Wayland. Native window,
graphics, clipboard and dialog dependencies contain platform-specific unsafe
code. The application uses only their safe interfaces. No additional GUI
dependencies are required by the headless build.

Use [GPL-3.0-only](../../LICENSE) across all first-party packages, including
the [independently distributed Anvil library](anvil-library.md#independent-distribution).
Inherit the license from the workspace. Apply the same policy to tools,
tests, documentation and other original material covered by the
[project license](../../README.md#license). Preserve third-party notices.
Reference JARs, generated worlds and decompiled material stay outside Git.
The Python controller and comparator are development tools only.
