# Roadmap to CrabGen 1.0.0

The [specification](specification-1.0.md) defines the release and the
[feature matrix](feature-matrix.md) tracks evidence. Keep P01–P13 as the
existing work areas. C01–C07 track G4 across those areas. Record the version,
consumer and tested scope when closing a requirement. Preserve the workspace,
standalone CLI, egui application and 26.4 regression coverage throughout.

## Concurrent primary workstreams

**Advance both priorities together for live Java 26.3 generation in Rustolia.**

| Workstream | Current work |
|---|---|
| [Public generation integration contract](#public-integration-contract) (G4) | C01–C07 cover capability discovery, API guarantees, an independent reference consumer and validation in Rustolia. |
| Vanilla parity (G1–G3) | Resolve decoration discrepancies and verify structure generation, activation, cross-chunk callbacks, scheduled ticks and entity data. Extend the same checks to every supported profile. |

For each new generation capability, deliver the public contract, capability
declaration, integration tests and vanilla evidence in the same change.
The matching unmodified Java server defines correctness in both consumers.
Follow stock behavior when Rustolia, Canvas or Paper differs. Document the
discrepancy and the inputs that reproduce it. Do not expose a compatibility switch.

### Migration order

Work on G4 throughout the migration. The first delivery is a playable chunk
requested by a player in a running Rustolia server. Start with the normal
Overworld. Work through P08–P11 for this case before broadening coverage.
Each step below needs only the parts of those work areas used by the test.

| Step | Work | Evidence before moving on |
|---|---|---|
| 1. Prepare the live API (G1, G2, P01, P04) | Register `versions/java-26-3` alongside 26.4. Pin stock inputs and map Rustolia's registry, statuses and chunk buffers to the [in-memory API](architecture.md#shared-contracts). | An independent caller can supply neighbors and inspect stage requirements without an offline session or worker pool. Reject mixed versions before mutation. Keep the 26.4 suite passing. |
| 2. Compare one requested stage (G2, G3, P08–P09) | Capture a terrain request from Rustolia. Run CrabGen on isolated inputs and perform the [first 26.3 comparison](#first-263-comparison) before changing live state. | Match stock terrain for the tested inputs. Locate the first divergence if results differ. Confirm the live holder was untouched. |
| 3. Serve the first live chunk (G3, P09–P11) | Run the verified stage on a Rustolia worker. Let the server finish stages still awaiting migration. Follow the [live test](testing.md#live-generation-in-rustolia) from player movement to client delivery and reload. | The client receives playable terrain. The verified stage commits once, edits survive reopening and overlapping or canceled requests produce no duplicate effects. Record latency and tick impact. |
| 4. Complete live generation (G2, G3, P08–P11) | Transfer remaining stages to CrabGen, including structures, cross-chunk decoration, lighting, spawn, population and pending work. Extend to every required preset and dimension. | Compare each stage with stock before retiring its old path. Repeat exploration, teleport, boundary and restart tests. Rustolia uses CrabGen for the entire generation sequence. |
| 5. Complete standalone support (P04–P07, P11–P12) | Route offline jobs through the same stages. Finish 26.3 save handling, expansion, maintenance, scheduling and interface coverage. | Both consumers match the same stock fixtures. A standalone save survives stock reload and extension. Reject mixed saves and checkpoints before mutation. |
| 6. Qualify both consumers (P13) | Run the full platform, compatibility and performance checks. | Meet the [release checklist](#release-checklist) with version-specific evidence. |

The [application packages](architecture.md#application-packages) now share
requests and command rendering through `crabgen-app`. Keep `crabgen-cli`
headless and `crabgen-gui` optional. Step 5 still needs the engine to serve
the offline stages. Preserve 26.4 behavior and the
[P12 workflows](#p12--complete-cli-and-egui-workflows).

[Engine checks](engine.md#verification) cover the first stage contract and
[stock terrain comparisons](terrain-26.3.md) cover fresh, structure-free
terrain. The [isolated host mapping](rustolia-26.3.md) matches both
squares. The [first live player request](rustolia-26.3.md#integrated-requests-and-restart)
reached the client and survived an edit and restart. A [trial chamber
request](rustolia-26.3.md#trial-chamber-request) also passed the packet,
start and restart checks. The [movement test](window-26.3.md#movement-into-a-retained-column)
covers queue-only changes on a retained owner. [In-flight tests](rustolia-26.3.md#stopping-a-request-and-replacing-an-empty-holder)
cover executor stop and overlapping pins during empty holder replacement.
Wider postprocessing, cancellation of an individual player lease
and replacement of a populated holder remain open.

### First 26.3 comparison

Reuse the coordinates of the [26.4 pilot](vanilla-26.4.md). Generate fresh
26.3 controls with seed 12345, normal Overworld and a 512-block square
centered at (16384, 16384). This covers chunks 1008 through 1039 on both
axes. Start with one carved chunk without structure effects. Compare block
states, biomes, update flags and heightmaps from stock, CrabGen and Rustolia
before replacing server code. Use the same verified settings in the first
live trial. Then include structure effects, expand to the full square and
repeat with seed zero across negative coordinates.

Capture the request type, initial neighbor states and observable placement
order. Reproduce a crossing feature in each observed order and compare each
run to its corresponding vanilla result. Keep ambiguous cases open. Expand
the [test suite](testing.md#expand-the-reference-harness) across presets,
dimensions and platforms. The 26.4 pilot remains a control for 26.4 only.

## Public integration contract

**G4 is required for 1.0.0 alongside G1–G3.** The
[integration contract](integration-contract.md) is authoritative for
external callers. Keep the [engine guide](engine.md) focused on practical
setup and examples. Track measured support in the [feature matrix](feature-matrix.md).

| Milestone | Work and evidence |
|---|---|
| C01 · Contract inventory and specification | Audit actual public calls and Rustolia usage from an external caller's perspective. Specify each operation's prerequisites, guarantees, ownership and limitations. Confirm a host can integrate using only public documentation and the API. |
| C02 · Explicit capability discovery | Give a bound world a programmatic query for executable, partial and unsupported operations before scheduling. Distinguish these answers from the release graph in `Profile`, `Stage` and `Step`. Test typed settings and restrictions, including rejection without silent fallback. |
| C03 · Formalize stage inputs and outputs | Specify typed operations, lifetimes, dependencies, neighbors, read and write bounds, order, returned effects and atomic commit scope. Cover starts, references, biomes, terrain, features, lighting, population, activation and finalization. Label unsupported and future operations explicitly. |
| C04 · Live execution and failure guarantees | Run synchronous calls on host workers with private results. Test typed errors, cancellation, stale holders, concurrent requests and retries. Recheck demand, ownership and all input revisions before committing the entire result once, including neighbor changes, marks and ticks. |
| C05 · Public API stability policy | Classify supported, experimental, transitional and internal interfaces before 1.0. Version the API independently of Minecraft and pin Git dependencies. Require migration notes, updated examples, consumer tests and a Rustolia compatibility review for breaking changes. |
| C06 · Independent reference consumer | Build an external Rust consumer whose only dependency is `crabgen-engine`. Exercise 26.3 with structures off and on, capability checks, supported stages and activation. Demonstrate rejection of invalid inputs and discard of stale results. |
| C07 · Rustolia validation | Validate the documented path in an isolated Rustolia `feat/crabgen-263` checkout. Record exact revisions, dependency pins and dirty status. Cover cold player demand, movement, cancellation, holder replacement, concurrency, scheduling, edits and restart. Coordinate upstream merges and removal of previous paths with maintainers. |

For C07, report throughput by stage, p50 and p95 request latency, tick
impact, peak worker count, memory use, queue depth, conversion and copying
costs, and cancellation and retry costs. Report correctness and
[performance](performance.md#live-exploration) separately for the same inputs.

### Initial G4 completion

Use the [published qualification](contract-validation-26.3.md) for the
first consumer and adapter evidence. Track [C01–C07](https://github.com/RustoliaMC/CrabGen/issues/216)
through review. The remaining generation work includes
[neighboring feature history](https://github.com/RustoliaMC/CrabGen/issues/215),
[structure placement and decoration](https://github.com/RustoliaMC/CrabGen/issues/219),
[lighting and finalization](https://github.com/RustoliaMC/CrabGen/issues/220),
[population](https://github.com/RustoliaMC/CrabGen/issues/221) and
[host tick execution](https://github.com/RustoliaMC/CrabGen/issues/222).

**Initial contract 0.1 qualified on 2026-12-17.** Use the linked evidence
to review or repeat each acceptance check.

- [x] The [public integration specification](integration-contract.md) is authoritative.
- [x] Rustolia can [discover executable capabilities](integration-contract.md#discovering-capabilities) programmatically.
- [x] [Stage contracts](integration-contract.md#operations) specify the guarantees of current operations.
- [x] [Lifecycle and publication](integration-contract.md#live-requests-cancellation-and-publication), [ownership](integration-contract.md#rustolia-ownership-and-migration) and [failures](integration-contract.md#failures-and-retry) cover concurrent requests.
- [x] The [pre-1.0 policy](integration-contract.md#public-api-stability-before-10) defines compatibility.
- [x] An [independent consumer](engine.md#reference-consumer) builds and exercises the engine.
- [x] The [automated checks](engine.md#verification) cover the public contract and existing providers.
- [x] The [isolated Rustolia integration](contract-validation-26.3.md) demonstrates the documented API.
- [x] [Open generation and parity work](feature-matrix.md) remains publicly tracked.
- [x] The [maintainer guide](engine.md) is ready for review.

Continue both primary workstreams after this checkpoint. Keep the contract
current through release. Full vanilla parity remains a separate release requirement.

## P01 · Domain and version contracts

**Depends on** the current planner. **Delivers** typed coordinates and units,
world definitions, seed input forms, dimension selection, operation requests,
capabilities and a compile-time version registry. Decide data preparation
early. See [architecture](architecture.md).

- Preserve the current planner's outputs and errors. Specify stable IDs and
  separate presentation from validation. Keep the main application buildable.
- Register the primary 26.3 provider (DataVersion 5023) alongside 26.4
  (5136). Advertise only measured capabilities. Keep version-specific
  decisions in providers and shared, verified algorithms in `crabgen-worldgen`.
- Define a stage contract for required neighbors, access, effects and
  completion. Verify that 26.3 advances from structure references to biomes
  while 26.4 also has a separate noise-biomes status.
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

## P04 · Versioned vanilla data and save formats

**Depends on** P01 for registry and generation inputs. Offline codecs and
storage also need P02–P03. **Delivers** built-in profile ingestion, world
and chunk codecs, lock handling and the native vanilla directory layout.
Follow [version support](version-support.md).

- Pin the stock JAR and data extraction for each release. Inspect metadata,
  dimension roots, settings, locks and partial statuses in all dimensions.
  Compare registries by resource name and block properties. Test state ID
  translation, biome resolution and buffer order at the Rustolia boundary.
- **Exit** when the Rust codecs read stock fixtures and round-trip a copied
  save with unknown fields intact. Check biome packing, entity and POI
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

## P07 · Offline scheduling and local control

**Depends on** P01 for scheduling, P04 for save sessions and the P05 journal
and P06 traversal for full recovery and selection tests.
**Delivers** [jobs](job-management.md), bounded queues,
world sessions, persistent state, typed events, IPC and resource limits.
Keep these responsibilities in `crabgen-app` and `crabgen-scheduler`.
Use synthetic tasks to isolate scheduling from terrain generation.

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

- Compare 26.3 interpolation, noise settings and default blocks against stock.
  Preserve 26.4 upscaling and material rules. Identical JSON definitions alone
  cannot establish identical execution.
- Verify signed boundaries, text encoding, random seed persistence, negative
  coordinates, overflow, precision and draw order with independently derived
  vectors. Include random interleaving of worlds to detect shared state.
- **Exit** when scalar tests pass across debug and release on both platforms.
  Document how vectors were derived. A black-box save cannot expose individual
  random draws. Do not claim direct stage equality from those tests alone.

## P09 · Biomes and terrain

**Depends on** P08 for generation. Use Rustolia's workers for the first
live tests. P07 supplies the offline scheduling tests. **Delivers** terrain,
biome assignment, structure dependencies that affect terrain, aquifers,
surface rules and carvers. See [generation pipeline](generation-pipeline.md).

- Run the [first 26.3 comparison](#first-263-comparison) and connect the
  verified terrain stage to a live ticket. Trace individual columns, region
  boundaries and stage inputs. Extend to the remaining presets, Nether and End.
  Show real terrain tasks overlapping within one region and compare their
  outputs with a single-worker run. Distinguish intermediate data from
  playable output.
- **Exit** when deterministic stage outputs match under the same inputs and
  history across schedules, boundary tests pass and stock comparisons cover
  every supported profile. Track later features separately. Never mark
  an intermediate chunk full.

## P10 · Structures, features and initial population

**Depends on** the relevant P09 terrain for placement. Supply structure
starts and references to P09 wherever they influence terrain.
**Delivers** structure starts and references, placement,
terrain adaptation, templates, processors, decorations, block entities, loot
metadata and initial population.

- Inventory built-in structures and features per release and dimension.
  Cover 26.3 ore replacement after air exposure, dripstone and placement
  rules. Keep the 26.4 ice cave cases in their own suite.
- Test crossing structures, overlapping writes, disabled structures and the
  effects of earlier neighbors. Compare both sides after each source, including
  block entities, random draws, heightmaps, structure progress and ticks.
- **Exit** when each supported placement has a verified handler, controlled
  replays match stock and variable outcomes have reproductions. Preserve
  unresolved cases as release blockers for the affected capability.

## P11 · Playable output and existing-world expansion

**Start live tests** with the first verified P09 stage. Full generation
requires P10. Standalone saves and recovery also depend on P04 and P07.
**Delivers** initial lighting, final population, pending ticks, spawn, game
settings, complete metadata and playable output in both consumers.

- **Live.** Run the [player exploration test](testing.md#live-generation-in-rustolia)
  as each stage moves to CrabGen. Verify results before plugin edits, then
  check callback order and activation separately. Keep a record of which
  implementation supplied each stage for every trial.
- **Offline.** Verify requested chunks using an independent decoder. Test
  creation, dimension travel, expansion on all four edges, restart with edits
  and a second job against completed output. Repeat P07 failure tests with real
  terrain. Verify the single-region and four-region J5 cases on one and many
  workers. Reconstruct cross-chunk progress when resuming.
- **Exit** when [vanilla qualification](version-support.md#vanilla-save-qualification)
  passes, existing edits survive, completed chunks avoid unintended regeneration
  and each host commits effects once. Coordinate removal of duplicate Rustolia
  algorithms with maintainers after replacements pass these checks. Confirm
  the server uses the library throughout generation.

## P12 · Complete CLI and egui workflows

Keep launch commands,
CLI syntax, exit codes and desktop controls stable. Completing the workflows
depends on P07 for the job model and P11 for final validation.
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

**Depends on** P01–P12 and C01–C07. **Delivers** the compatibility matrix, independently
reproducible correctness and [performance reports](performance.md), final
documentation and release artifacts. Profile before optimizing. Re-run all
affected parity and recovery tests after each optimization.

### Release checklist

- [ ] Every required [feature row](feature-matrix.md) has concrete verification
  evidence. No unimplemented, partial or unexplained divergent behavior remains
  within the advertised scope.
- [ ] G4 meets the [initial acceptance checks](#initial-g4-completion) for
  the release revision. Verify the reference consumer and Rustolia against
  the public contract. Qualify full vanilla parity independently.
- [ ] Build the engine as an independent dependency without desktop, CLI,
  offline job or file writer dependencies. Verify the CLI and desktop use
  the shared application API and Rustolia uses the same generation stages.
- [ ] Qualify stock 26.3 on Windows and Linux x86-64 across all required
  dimensions and presets. Cover creation, reload, edits, maintenance and
  expansion. Run 26.4 regressions against stock 26.4. Record exact JAR and
  data hashes. Verify generation without Java or Python after setup.
- [ ] Compare deterministic fields across platforms, profiles, workers,
  pauses and restarts with equivalent execution histories. Compare differing
  histories separately against vanilla. Require traceable evidence for
  variation. Never apply a blanket mismatch threshold.
- [ ] Exercise live region crossings, overlapping requests and restart with
  no duplicate activation. Report request-to-playable latency and server
  tick impact separately from offline throughput.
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
