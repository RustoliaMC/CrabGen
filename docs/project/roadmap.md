# Roadmap to CrabGen 1.0.0

The [specification](specification-1.0.md) defines scope and the
[feature matrix](feature-matrix.md) records progress. Phase IDs are stable.
Close a phase when its exit checks have evidence.
Deliver working CLI functionality throughout development.

## Vanilla parity first

Start with the [stock 26.4 pilot](vanilla-26.4.md). Use seed 12345, the
normal Overworld with structures, and a 512-block square centered at
(16,384, 16,384). The existing planner covers chunks 1008 through 1039 on
both axes. Keep the stock trials as independent controls.

| Order | Work to prioritize | Evidence |
|---|---|---|
| 1 | P01. Bind the square plan to the exact game version, effective seed, dimension and settings. Capture the vanilla test inputs. | The plan requests 1,024 chunks. A mismatched version or seed fails comparison. |
| 2 | P02–P04. Read a stock region and decode its sections, palettes and metadata. Write a copy in the same format. | An independent reader reports the same decoded values. This checks storage only. |
| 3 | P08–P09. Implement seed streams, climate, biomes and terrain for that case. Use a single worker to isolate differences, then exercise the P07 parallel scheduler. | Reproducible numeric tests and coordinate-level reports for comparable fields. |
| 4 | P10–P11. Complete features, lighting, population, spawn and persistence. Produce a fresh save entirely in Rust. | Compare all requested chunks before startup. Open a copy in stock 26.4, save, restart and generate adjacent terrain. |
| 5 | Expand the [test suite](testing.md#expand-the-reference-harness) across seeds, boundaries, dimensions and presets. | Record differences and repeatability separately for each case. Complete [vanilla save qualification](version-support.md#vanilla-save-qualification). |

Use the parts of each phase needed for these checks first. The full exit
criteria below still apply to the release. Maintenance commands, extra shapes,
background control and GUI work can wait while developing the generator.
Keep the [CLI reference](../user-guide/commands.md) current. W6
[server exports](version-support.md#deferred-exports) are unscheduled.

## P01 · Domain and version contracts

**Depends on** the current planner. **Delivers** typed coordinates and units,
world definitions, seed input forms, dimension selection, operation requests,
capabilities and a compile-time version registry. Decide data preparation
early. See [architecture](architecture.md).

- Preserve the current planner's outputs and errors. Specify stable IDs and
  separate presentation from validation. Keep the main application buildable.
- Register a skeletal 26.4 provider with unavailable features reported honestly.
  Use a test-only provider with a deliberately different codec or stage rule
  to demonstrate extension without global version branches.
- **Exit** when tests reject unknown versions, unsupported presets, invalid
  bounds and conflicting settings before touching a save. Record a clean
  offline data preparation plan.

## P02 · Bounded NBT

**Depends on** no generator code. **Delivers** an independent typed reader
and writer, limits, error context, compressed input boundaries and fixtures.

- Exercise Java string encoding, numeric widths, arrays, lists, nested
  compounds, unknown fields, empty values and invalid or truncated inputs.
- **Exit** when reference records round-trip through an independent decoder,
  malformed lengths and deep nesting fail within limits and parser fuzzing has
  reproducible regression cases. Keep raw Anvil operations independent of NBT.

## P03 · Reusable Anvil package

**Depends on** P02 only for the optional NBT adapter. Raw storage can proceed
immediately. **Delivers** the [Anvil library](anvil-library.md), raw and decoded-byte
access, writes, deletion, sidecars, integrity checks, compaction and file recovery.

- Begin with read-only indexing and slot tests. Add codec fixtures before
  mutation. Add staged updates and failure injection before compaction.
- **Exit** when every file and compression fixture passes, untouched slots
  survive editing, an interrupted write is recoverable and an external consumer
  can use the packaged crate without engine dependencies. Verify the packaged
  manifest reports `GPL-3.0-only` and the license text is included. Do not
  publish during the build.

## P04 · Vanilla Java 26.4 data and save format

**Depends on** P01–P03. **Delivers** built-in profile ingestion, world and
chunk codecs, lock handling and the native vanilla directory layout.
Follow [version support](version-support.md).

- Pin the stock JAR and inspect metadata, dimension roots, settings, locks
  and chunk states on disposable vanilla fixtures. Cover all three dimensions.
- **Exit** when the Rust codecs read stock fixtures and round-trip a copied
  save with unknown fields intact. Check 26.4 biome packing, entity and POI
  records, seed fidelity, wrong layouts, unsupported packs, mixed versions
  and busy-world rejection. Do not infer full generation support from decoding.

## P05 · Inspection and maintenance

**Depends on** P04 and current square selections. **Delivers** read-only
inspection and verification, previewed trimming and compaction. Implement the
cross-file journal before enabling destructive operations.

- Target square fixtures first. Distinguish missing, partial and corrupt
  records. Include related stores and sidecars. Exercise both trim directions
  and thresholds immediately below, at and above the inhabited-time limit.
- **Exit** when dry-run changes no files, confirmation rejects changed inputs,
  the deleted set matches the approved set, retained edits survive reopening,
  and failure injection leaves a recoverable consistent result. Repeat for all
  shapes after P06.

## P06 · Selection and single traversal

**Depends on** P01 for geometry and P04 for saved anchors. **Delivers** all
nine shapes, units, opposite corners, spawn and border import, adjustment,
exact counts, region masks and lazy Hilbert traversal.

- Define and test each shape's edge behavior. Compare small masks with a
  simple independent enumerator. Test odd extents, negative centers, holes,
  narrow rectangles and clipped regions. Review Chunky compatibility cases.
- **Exit** when [selection fixtures](specification-1.0.md#selection-and-planning)
  match, planning and maintenance share membership, traversal visits each
  selected coordinate once and planning memory is independent of total chunks.
  Estimates may remain unavailable until measured data exists.

## P07 · Concurrent engine and local control

**Depends on** P01 for scheduling, P04 for save sessions and the P05 journal
and P06 traversal for full recovery and selection tests.
**Delivers** [jobs](job-management.md), bounded queues,
world sessions, persistent state, typed events, IPC and resource limits.
Exercise the scheduler with synthetic staged jobs before real terrain exists.

- Prove [parallel generation within one job](testing.md#prove-parallel-work-within-a-single-job)
  using independent tasks in one region. Require overlap on separate workers,
  ordered execution for dependencies and progress with a single worker.
- Start two worlds plus a second dimension. Limit active jobs to exercise the
  queue. Vary weights, workers and RAM. Simulate slow writes, full disks,
  cancellations, worker errors, lost clients and process termination.
- **Exit** when the single-job tests pass, counters reconcile, unrelated jobs
  progress through a failure, clients reconnect safely, conflicting writers
  cannot coexist and every forced interruption restores a consistent checkpoint.
  Distinguish synthetic scheduling evidence from generated-world tests.

## P08 · Seeded algorithms and built-in data

**Depends on** P01 and the P04 profile inputs. **Delivers** numeric and text
seed resolution, random streams, noise and density evaluation, climate inputs,
versioned registries and immutable sampler state.

- Verify signed boundaries, text encoding, random seed persistence, negative
  coordinates, overflow, precision and draw order with independently derived
  vectors. Include random interleaving of worlds to detect shared state.
- **Exit** when scalar tests pass across debug and release on both platforms.
  Document how vectors were derived. A black-box save cannot expose individual
  random draws. Do not claim direct stage equality from those tests alone.

## P09 · Biomes and terrain

**Depends on** P08 for generation and P07 for parallel validation.
**Delivers** the first end-to-end internal terrain
pass, biome assignment, structure dependencies that affect terrain, aquifers,
surface rules and carvers. See [generation pipeline](generation-pipeline.md).

- Start with the normal Overworld pilot. Extend to the remaining presets,
  Nether and End. Trace individual columns, region boundaries and stage inputs.
  Show real terrain tasks overlapping within one region and compare their
  outputs with a single-worker run. Distinguish intermediate data from
  playable output.
- **Exit** when all supported profiles produce reproducible stage artifacts
  across schedules, boundary tests pass and comparable final-save differences
  are recorded. Track unimplemented later features separately. Never mark an
  intermediate chunk full.

## P10 · Structures, features and initial population

**Depends on** P09. **Delivers** structure starts and references, placement,
terrain adaptation, templates, processors, decorations, block entities, loot
metadata and initial population.

- Inventory the built-in 26.4 structures and features by dimension. Exercise
  crossing structures, overlapping writes, disabled structures and neighboring
  source effects. Resolve reference ordering explicitly.
- **Exit** when every supported built-in placement has implementation and
  test coverage, relevant fixtures reproduce across worker counts and changes
  in traversal priority, and disagreements have traceable cases.

## P11 · Playable output and existing-world expansion

**Depends on** P04, P07 and P10. **Delivers** light, population finalization,
pending ticks, spawn, game settings, complete metadata and durable playable saves.

- Verify all selected chunks with an independent decoder. Test fresh creation,
  save and reload, travel between dimensions, expansion on all four edges and
  restart with edits. Run a second job against completed output.
- **Exit** when the [vanilla checks](version-support.md#vanilla-save-qualification)
  pass, no completed requested chunk regenerates unexpectedly, protected
  edits survive and interrupted, resumed and concurrent jobs match a clean
  generation. Repeat P07's failure tests with real storage and terrain. Verify
  the single-region and four-region J5 fixtures with one and many workers.

## P12 · Complete CLI and egui workflows

**Depends on** P07 for the job model and P11 for final validation.
**Delivers** headless and desktop workflows covering the required operations
in the [feature matrix](feature-matrix.md).

- Test GUI request to copied command to parsed request round trips. Include
  spaces, Unicode paths, negative seeds, invalid settings and trim confirmation.
  Exercise background control from a second terminal, reload, silent output,
  JSON consumers and progression while the desktop UI is idle.
- **Exit** when both interfaces reach identical outcomes, the headless build
  excludes GUI dependencies, UI interaction never blocks workers, and help,
  examples, procedures and limitations match both builds. Omit maps and previews.

## P13 · Qualification and release

**Depends on** P01–P12. **Delivers** the compatibility matrix, independently
reproducible correctness and [performance reports](performance.md), final
documentation and release artifacts. Profile before optimizing. Re-run all
affected parity and recovery tests after each optimization.

### Release checklist

- [ ] Every required [feature row](feature-matrix.md) has concrete verification
  evidence. No unimplemented, partial or unexplained divergent behavior remains
  within the advertised scope.
- [ ] Qualify Windows x86-64 and Linux x86-64 with both CLI and desktop packages.
  Test vanilla 26.4 on both operating systems across all dimensions and
  presets, new saves, edits, maintenance and offline expansion. Record the
  exact vanilla JAR and data hashes. No Java, Python or running Minecraft
  dependency during CrabGen generation.
- [ ] Rust outputs agree for fixed inputs across platforms, build profiles,
  workers, scheduling, pauses and restarts. Compare decoded values with stock
  vanilla. Document observed reference variability with repeat runs, precise
  fields, coordinates and rationale. No blanket mismatch threshold.
- [ ] Recovery tests pass for interruption, low disk, stale settings and
  concurrent access. No silent loss of unrelated records, edits or metadata.
- [ ] Publish [single-world scaling](performance.md#single-world-scaling)
  separately from mixed multi-world throughput. Include resource limits,
  validation results, limitations, the long-running backpressure test and
  reproduction commands.
- [ ] Run [required checks](../../AGENTS.md#verification), check both build
  feature sets, verify `GPL-3.0-only` across workspace packages and review
  third-party licenses and notices. Verify reproducible data setup and exclude
  local saves, credentials, server JARs and decompiled sources.
- [ ] Validate clean installations, binaries, checksums, release notes, known
  limitations and operator documentation. Update the command reference and
  supported-version list. Tag 1.0.0 only after the evidence is reviewed.

[Project guide](README.md) · [Architecture](architecture.md) · [Specification](specification-1.0.md)
