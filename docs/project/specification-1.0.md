# CrabGen 1.0.0 product specification

**Primary target · Minecraft Java Edition 26.3 · Windows and Linux x86-64**

This specification defines the 1.0.0 requirements. The standalone generator targets
26.4. Keep its capabilities and regression tests while extending the
[26.3 engine](engine.md). The [feature matrix](feature-matrix.md) records evidence by version.
The [command reference](../user-guide/commands.md) describes what runs today.

## Release promise

**The public integration contract and vanilla parity are concurrent primary
priorities for live generation in Rustolia on Java 26.3.** A player entering
new terrain must receive playable chunks on demand without pregenerating an
area or stopping the server. The [migration](roadmap.md#migration-order)
starts with one verified stage. G3 requires CrabGen to supply every stage.
G4 requires a documented, testable public API for integrating those stages.

The standalone application uses the same Rust library to create playable
vanilla worlds, extend compatible stopped saves and manage offline jobs.
Once the version data is ready, generation runs on the CPU without a
Minecraft Java server, JVM or Python runtime.

The standalone CLI and native egui desktop remain first-class interfaces.
A user can generate a single world on multiple cores or run multiple worlds
under shared CPU, memory and disk limits. Desktop users can copy an equivalent
CLI command. Headless users can disconnect, reconnect and manage work locally.

## Generation correctness

**The unmodified Minecraft Java Edition server for the selected release
defines correctness for both consumers.** Compare 26.3 with stock 26.3 and
26.4 with stock 26.4. Qualify each capability separately. Existing 26.4
results remain regression evidence for that version only.

Preserve vanilla quirks, random draws, neighboring writes and the effects of
generation order. Compare like inputs and observable execution histories.
When vanilla varies, retain the cases, identify the cause where possible and
document the variation. An unexplained difference remains open. Do not add
alternative algorithms or a setting to change parity behavior.

If Rustolia, Canvas or Paper differs, follow vanilla and document the discrepancy.
Check Rustolia's generation before plugin changes and test host callbacks
separately. Chunky informs the standalone [commands](https://github.com/pop4959/Chunky/wiki/Commands),
[shapes](https://github.com/pop4959/Chunky/wiki/Shapes) and
[task controls](https://github.com/pop4959/Chunky/wiki/Tasks) only.

## Shared generation and Rustolia

| Requirement | Behavior required for 1.0.0 |
|---|---|
| G1 · Version isolation | Bind each world to an exact provider, registry, seed and settings. Prioritize 26.3 and preserve existing 26.4 behavior. Reject unsupported data, stages and mixed versions before mutation. |
| G2 · Incremental generation | A Rust caller can request individual stages in memory, supply the required neighbors and reuse worker state. Cover structures, biomes, terrain, decoration, initial lighting, population, spawn and finalization. Return pending work and all affected chunk data without a save or a private worker pool. |
| G3 · Rustolia integration | Rustolia uses CrabGen as its sole generation implementation for 26.3 across the dimensions and presets in W3. The host owns tickets, region access, scheduling, plugin callbacks, live entities, later simulation and persistence. Verify each replacement before retiring the duplicate server path. |
| G4 · Public generation integration contract | An independent Rust host can discover and use supported operations through `crabgen-engine` using the [authoritative integration contract](integration-contract.md). Specify capabilities, inputs, outputs, ownership, lifecycle, ordering, concurrency, failure and API compatibility. Require automated contract checks, a reference consumer and demonstrated Rustolia integration under [C01–C07](roadmap.md#public-integration-contract). |

Each new generation capability includes its public contract, programmatic
capability declaration, integration tests and same-release vanilla evidence
in the same change. The [engine guide](engine.md) shows maintainers how to
call the API. Publish unsupported stages, restrictions and unresolved parity
differences in the [feature matrix](feature-matrix.md).

A live request may encounter saved, partial or already requested terrain.
Preserve existing edits and completed work. Bound work in flight and keep
generation and waits for dependencies off the server tick path. A player
leaving must not cancel work another player still needs. Reject stale results
and apply structures, residents and scheduled updates exactly once. Rustolia
alone writes its active save.

Verify [live exploration](testing.md#live-generation-in-rustolia) through
client delivery, unload and restart. Measure request-to-playable latency
and tick impact separately from offline throughput. The following standalone
requirements apply to the offline application.

## World creation and expansion

| Requirement | Behavior required for 1.0.0 |
|---|---|
| W1 · New save | Select name, destination, version and seed. Create a complete vanilla save that the matching stock server can open, save and extend. Refuse a conflicting destination. Default to the normal Overworld. |
| W2 · Seed | Accept signed 64-bit numbers including zero, Minecraft-compatible text and a random choice. Distinguish empty input from zero. Resolve randomness once, show the effective seed and persist it before scheduling. |
| W3 · Dimensions | Support Overworld, Nether and End. Support normal, large biomes, amplified and superflat Overworld presets. Resolve independent selections per dimension under one shared world definition. |
| W4 · Settings | Support structures, game mode, difficulty, hardcore, cheats, bonus chest, game rules, world border and default or explicit spawn. Validate combinations against the version. Persist settings and honor generation effects. |
| W5 · Existing save | Inspect a stopped world of a supported version, inherit its settings and generate missing chunks. Preserve existing full chunks, player edits, player files, entities, inventories, points of interest and unrelated metadata. Repeating a completed request skips it. |
| W7 · Compatibility | Use only built-in vanilla generation data and settings supported by the selected provider. Reject incompatible versions, required upgrades or blending, custom generators, unsupported packs or ambiguous layouts before mutation. Explain the reason and offending input. |

Use the [version support rules](version-support.md) for data acquisition,
vanilla save qualification and partial chunks. Selecting a Nether area never silently
changes the Overworld selection. A new save still needs valid Overworld spawn
data when the requested work is elsewhere. List required bootstrap work
separately in the plan.

## Selection and planning

**S1 · Shapes.** Support square (default), rectangle, circle, ellipse, triangle,
diamond, pentagon, hexagon and star. Rectangle and ellipse accept independent
X and Z extents. Shape determines membership. Use region-aligned Hilbert order for offline
region traversal. Rustolia schedules live requests through its chunk tickets.
Neither policy dictates the order of overlapping feature writes.

**S2 · Input.** Accept explicit block coordinates, world spawn, the saved world
border or two opposite corners. Support radius, separate radii, full side or
width and depth, and expanding or contracting a selection. Distinguish blocks
from chunks and support Chunky's size shorthand such as `10k` and `625c`.
Reject conflicting forms. Use the chosen dimension's block coordinates.
Importing a border reads it. Setting a border is a separate world-setting action.

**S3 · Exactness.** Preserve the existing square planner's rule. For side W
and center C, include blocks from `C - floor(W/2)` up to but excluding
`C - floor(W/2) + W`. Divide by 16 with floor semantics. Include each
intersecting chunk once. Radius R means width 2R. Validate every axis and reject
empty, overflowing and out-of-world selections. Report how corners, rotation,
edge contact and rounding resolve. Capture coordinate fixtures for every shape
before claiming matching Chunky boundaries. Document any variance explicitly.

**S4 · Review.** Planning is read-only. Display resolved version, settings,
dimension, center, shape, units, extents, destination, exact requested count,
existing and remaining counts when known, and separate supporting work.
Estimate space and time using measured inputs, or say the estimate is unavailable.
Never create a world just to obtain an estimate. If spawn must be resolved first,
make that dependency explicit.

| Square acceptance fixture | Inclusive chunks on each axis | Count |
|---|---|---:|
| Side 512 at (256, 256) | 0 to 31 | 1,024 |
| Side 512 at (0, 0) | −16 to 15 | 1,024 |
| Side 512 at (16,384, 16,384) | 1008 to 1039 | 1,024 |
| Side 10,000 at (0, 0), or radius 5,000 | −313 to 312 | 391,876 |

## Jobs and interaction

- **J1 · Concurrent jobs.** Start several independent worlds in one application.
  Queue excess work, set priorities and run compatible dimensions of a world
  concurrently. Prevent overlapping writers. A failed job must not cancel
  unrelated jobs.
- **J2 · Lifecycle.** Start, pause, resume and cancel one job or all jobs.
  Checkpoint paused work. Resume after restart and recover interrupted jobs
  without duplicating writes. Cancellation discards pending work and keeps
  committed chunks. Retain job history, reusable configurations and duplication.
- **J3 · Resource controls.** Set global worker count, memory budget, maximum
  active jobs and disk write concurrency. Provide per-job worker limits and
  priorities, compression selection, low-space pause and graceful shutdown.
- **J4 · Feedback.** Show job and aggregate progress, saved and skipped counts,
  current coordinates, elapsed time, throughput, ETA, resource use and errors.
  Provide configurable update interval, silent operation, structured JSON progress
  and explicit status queries. Reload configuration and saved jobs safely.
- **J5 · Parallel generation within one job.** Run independent chunk stages
  in parallel within a single dimension, even when the entire selection fits
  in one region. With sufficient ready work and memory, one job can use all
  workers allowed by J3. Support a single worker as well. For fixed inputs and
  the same observable placement order, changing workers must preserve
  deterministic decoded fields. Test other valid orders against vanilla.
- **I1 · Interfaces.** Provide a headless CLI and optional egui desktop UI.
  Both use the same application crate for plans, defaults, validation and
  controls. Support multi-job configuration files, a copyable CLI equivalent
  and benchmark and version information. A headless build has no GUI
  dependencies.
- **I2 · Background work.** Provide a local background runner and same-user
  interprocess communication (IPC). Closing a client leaves background jobs
  running. Support reconnect, status, submission and control from another local
  session. No remote management service.

See [job management](job-management.md) for lifecycle rules, example workflows
and recovery. Show progress as text, counts and ordinary progress indicators.
There is no world visualization requirement in this release.

## Save management

- **M1 · Inspect and verify.** Provide read-only discovery of version, layout,
  dimensions, settings and coverage. Report missing, incomplete and corrupt
  records separately with file, location and reason. Never repair on read.
- **M2 · Trim.** Support removal outside the selection by default or explicitly
  inside it, optionally restricted to chunks with inhabited time **less than or
  equal to** a supplied tick threshold. This follows the
  [Chunky trim options](https://github.com/pop4959/Chunky/wiki/Commands#trim).
  Show affected dimensions, chunks, files and estimated reclaimable space.
  Dry-run must leave the save unchanged. Require explicit confirmation of a
  current plan, advise making a backup and reject a stale or ambiguous selection.
  Treat missing filter data as unknown, never as zero.
- **M3 · Compact.** Reclaim unused sectors in affected files and allow standalone
  compaction. Preserve all retained records and their semantics. Coordinate
  terrain, entity, point-of-interest (POI) and external payload changes. Verify
  after writing. Recovery from an interrupted CrabGen write is required.
  Automated repair of pre-existing corruption is excluded.

## Completion criteria

**Public integration contract (G4).** Meet the [initial contract milestone](roadmap.md#initial-g4-completion)
and keep it current through 1.0.0. A host must be able to determine support
before scheduling work and use every supported operation without consulting
implementation internals. The initial milestone may close while parity work
continues. Full vanilla parity remains a separate release requirement.

**Shared engine and live server.** Exercise the same 26.3 generation stages
through an independent library caller, the application and Rustolia. Compare
with stock at stage boundaries and at completion. Verify overlapping player
requests, unload and reload, entity activation, edited chunks, restart and
continued exploration across region and dimension boundaries.

**Standalone application.** A completed job accounts for each requested chunk
as previously complete or durably generated. The save includes metadata,
structure references, lighting, pending updates and population. A disposable
copy opens, saves, reopens and extends in the matching stock release.
Failed or incomplete jobs cannot report success or 100% completion.

Require independently verified repeatability under controlled conditions,
vanilla comparisons, safe save handling, single-world parallelism, multi-job
operation and platform qualification. Review the [release gates](roadmap.md#release-checklist).
A global block-match percentage cannot demonstrate parity.

## Deferred work

**W6 · Convenience exports.** Fabric, Paper, Folia and Canvas save conversion
and export testing remain [deferred](version-support.md#deferred-exports).
Rustolia consumes the library in memory under G3.

## Explicit exclusions

- Standalone writes to active saves or server-specific layouts, including
  Bukkit, CraftBukkit and Spigot. The standalone writer uses vanilla layouts.
- Custom generation datapacks, mods, server-specific terrain behavior,
  plugin APIs inside CrabGen, player permissions and arbitrary layout
  definitions. Diagnose unsupported content before writing.
- Upgrades, downgrades, old-world blending, automatic corruption repair
  and release targets beyond Java 26.3 and the retained 26.4 provider.
- Alternate traversal patterns, custom pattern files, GPU generation,
  distributed execution, network administration, a TUI, maps, renderers,
  live chunk views, terrain previews and noise visualizations.
- Release support for macOS, ARM64, 32-bit systems or other platforms.

[Project guide](README.md) · [Architecture](architecture.md) · [Roadmap](roadmap.md)
