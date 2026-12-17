# CrabGen 1.0.0 product specification

**Approved target for development · Minecraft Java Edition 26.4 · Windows and Linux x86-64**

This document defines the release requirements. The [feature matrix](feature-matrix.md)
tracks evidence and gaps. The [command reference](../user-guide/commands.md) covers
the software that works today. Names and syntax in design examples are proposals.

## Release promise

A user can create a playable **vanilla Java 26.4** save or extend a compatible,
stopped vanilla save without starting Minecraft. CrabGen uses multiple CPU
cores to generate a single world. One process can also generate several worlds
concurrently under a shared CPU, memory and disk budget. A desktop user can
copy an equivalent CLI invocation. A headless user can disconnect, reconnect
and manage work locally.

The two reference points serve different purposes. **Chunky defines the user
workflows. Stock Java 26.4 defines the world data.** Target the offline
equivalents of Chunky's [commands](https://github.com/pop4959/Chunky/wiki/Commands),
[shapes](https://github.com/pop4959/Chunky/wiki/Shapes) and
[task controls](https://github.com/pop4959/Chunky/wiki/Tasks). Validate behavior
independently. No server, plugin, connected player, Java or Python runtime is
required to run the production generator. Generation runs on the CPU.

## World creation and expansion

| Requirement | Behavior required for 1.0.0 |
|---|---|
| W1 · New save | Select name, destination, version and seed. Create a complete vanilla 26.4 save that stock Minecraft can open, save and extend. Refuse a conflicting destination. Default to the normal Overworld. |
| W2 · Seed | Accept signed 64-bit numbers including zero, Minecraft-compatible text and a random choice. Distinguish empty input from zero. Resolve randomness once, show the effective seed and persist it before scheduling. |
| W3 · Dimensions | Support Overworld, Nether and End. Support normal, large biomes, amplified and superflat Overworld presets. Resolve independent selections per dimension under one shared world definition. |
| W4 · Settings | Support structures, game mode, difficulty, hardcore, cheats, bonus chest, game rules, world border and default or explicit spawn. Validate combinations against the version. Persist settings and honor generation effects. |
| W5 · Existing save | Inspect a stopped 26.4 world, inherit its settings and generate missing chunks. Preserve existing full chunks, player edits, player files, entities, inventories, points of interest and unrelated metadata. Repeating a completed request skips it. |
| W7 · Compatibility | Only built-in vanilla generation data and supported 26.4 settings. Reject incompatible versions, required upgrades or blending, custom generators, unsupported packs or ambiguous layouts before mutation. Explain the reason and offending input. |

Use the [version support rules](version-support.md) for data acquisition,
vanilla save qualification and partial chunks. Selecting a Nether area never silently
changes the Overworld selection. A new save still needs valid Overworld spawn
data when the requested work is elsewhere. List required bootstrap work
separately in the plan.

## Selection and planning

**S1 · Shapes.** Support square (default), rectangle, circle, ellipse, triangle,
diamond, pentagon, hexagon and star. Rectangle and ellipse accept independent
X and Z extents. Shape determines membership. The only traversal strategy in
1.0.0 is region-aligned Hilbert order.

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
  workers allowed by J3. Support a single worker as well. For fixed inputs,
  varying worker count or completion order must preserve decoded world data.
- **I1 · Interfaces.** Provide a headless CLI and optional egui desktop UI.
  Both use the same plans, defaults, validation and controls. Support multi-job
  configuration files, a copyable CLI equivalent and benchmark and version
  information. A headless build has no GUI dependencies.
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

A completed generation job has reconciled every requested chunk as either
previously complete or durably generated. The save includes correct metadata,
structure references, lighting, pending updates and population. It opens,
saves, reopens and extends beyond the selected area in stock Java 26.4.
A failed or incomplete job cannot report success or 100% completion.

Require independently verified repeatability, vanilla comparisons, safe save
handling, single-world parallelism, multi-job operation and platform
qualification. See the [release gates](roadmap.md#release-checklist). Do not
substitute a percentage of matching air blocks for evidence of parity.

## Deferred work

**W6 · Convenience exports.** Revisit Fabric, Paper, Folia and Canvas after
vanilla parity. Keep this ID for tracking. No server selection, export
conversion, third-party fixtures or third-party server tests are required
for the current release plan. See [deferred exports](version-support.md#deferred-exports).

## Explicit exclusions

- Writing or modifying server-specific layouts, including Bukkit, CraftBukkit
  and Spigot. Only the standard vanilla layout is in scope.
- Custom world generation datapacks, mods, server-specific generator behavior,
  running-server integration, plugin APIs, player permissions and arbitrary
  layout definitions. Existing unsupported content must produce diagnostics.
- Upgrades, old-world blending, automatic corruption repair and support for
  versions other than Java 26.4. The architecture must accept future versions.
- Alternate traversal patterns, custom pattern files, GPU generation,
  distributed execution, network administration, a TUI, maps, renderers,
  live chunk views, terrain previews and noise visualizations.
- Release support for macOS, ARM64, 32-bit systems or other platforms.

[Project guide](README.md) · [Architecture](architecture.md) · [Roadmap](roadmap.md)
