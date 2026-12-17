# CrabGen development guide

The [CLI and desktop](../user-guide/README.md) plan nine shapes, verify squares,
[create experimental saves](creation.md) and [measure in-memory terrain](scheduler.md#terrain-benchmark).
The [Python tools](../../test/README.md) compare stock saves and Rust copies.
The standalone generator targets **Java 26.4**. The [migration plan](roadmap.md#migration-order)
prioritizes **live Java 26.3 generation in Rustolia**. Start with a
[player request through client delivery and reload](testing.md#live-generation-in-rustolia).
Keep the standalone CLI, egui desktop and 26.4 regression coverage on
Windows and Linux x86-64. Stock Java of the same release defines generation
correctness in both consumers. Save [exports](version-support.md#deferred-exports)
remain deferred.

## Start here

1. See [Contributing](../../CONTRIBUTING.md) for setup and local checks.
   Read the [1.0.0 specification](specification-1.0.md) for scope and exclusions.
2. Find the requirement and its current evidence in the
   [feature matrix](feature-matrix.md).
3. Use the [architecture](architecture.md) to identify the component responsible
   and the [roadmap](roadmap.md) to check dependencies and exit criteria.
4. For Rustolia, start with the [public generation contract](integration-contract.md)
   and [reference consumer](engine.md#reference-consumer).
5. Follow the [two primary workstreams](roadmap.md#concurrent-primary-workstreams).
   Keep [client and application responsibilities](architecture.md#application-packages)
   separate. Use fresh 26.3
   controls for the [first comparison](roadmap.md#first-263-comparison).

## Design guides

| If you are working on… | Read |
|---|---|
| Component ownership, dependency direction, builds | [Architecture](architecture.md) |
| Region files, compression, sidecars, safe writes and reuse | [Anvil library](anvil-library.md) |
| Vanilla save compatibility, deferred exports and adding versions | [Version support](version-support.md) |
| Preparing a local registry and climate cache | [Version data](version-data.md) |
| Checking density values and saved biome IDs | [26.4 terrain tests](density-26.4.md) |
| Comparing local fluid pockets and solid material rules | [Aquifers](aquifers.md) and [ore veins](veins.md) |
| Generating in-memory terrain and computing heights | [Terrain pass](terrain-26.4.md) and [heightmaps](heightmaps.md) |
| Generating other dimensions and Overworld presets | [Nether](nether.md), [End](end.md), [Amplified and Large Biomes](terrain-26.4.md#amplified-and-large-biomes), [Superflat](flat.md) |
| Choosing structure candidates and applying selected terrain adjustments | [Structure sets](placement.md), [start eligibility](starts.md), [stronghold rings](rings.md), [stronghold layout](stronghold.md) and [density adjustments](beardifier.md) |
| Encoding partial section fields and postprocessing requests | [Terrain records](terrain-records.md), [full chunk encoding](complete-records.md) and [stock checkpoint continuation](proto.md) and [decorated save trials with live population and neighbor checkpoints](decorated.md) |
| Diagnosing pieces and planning decoration steps | [Fresh and saved structure inputs](structure-inputs.md), [template transforms](templates.md), [template placement and igloos](template-blocks.md), [pieces and references](pieces.md), [mineshaft networks](mineshafts.md), [mineshaft placement](mineshaft-blocks.md), [monument placement](monument-blocks.md), [shipwrecks and ocean ruins](marine-blocks.md), [trial chamber placement](trial-blocks.md), [template entity conversion](template-entities.md), [ruined portal starts](portals.md), [ruined portal placement](ruined-portal-blocks.md), [mansions](mansions.md), [jigsaw starts](jigsaw.md) and [decoration order and filters](decoration.md) |
| Placing settlements and scattered structures | [Mansion placement](mansion-blocks.md), [stronghold placement](stronghold-blocks.md), [outposts, trail ruins and ancient cities](relic-blocks.md), [scattered structures](scattered-blocks.md), [complete Overworld feature inventory](neighborhood.md#normal-overworld-feature-coverage), [settlement processors](settlement-blocks.md), [village piles](piles.md) and [block entities and cushions](settlement-entities.md) |
| Decorating the Nether and End | [Nether features](nether-features.md), [fortress selection and placement](fortress.md), [bastions](bastion.md), [fossils and ruined portals](nether-ruins.md), [End features](end-features.md) |
| Generating End cities | [City starts and layout](end-city.md), [blocks, loot and inhabitants](end-city-blocks.md) |
| Computing initial sky and block light | [Initial lighting](light.md) |
| Planning initial creature groups | [Creature population](population.md), [live placement and species rules](population-rules.md) and [entity records](entities.md) |
| Deriving fresh points of interest from final blocks | [Point records and tickets](poi.md) |
| Applying configured features | [Nested placements](branches.md), [ores](ores.md), [lava lakes and sulfur pools](lake.md), [geodes](geode.md), [monster rooms](rooms.md), [underwater magma](magma.md), [simple blocks](simple-blocks.md), [block columns](columns.md), [trees](trees.md), [multiface growth](multiface.md), [icebergs](icebergs.md), [ice caves and dripstone](ice-caves.md), [lush caves](lush.md), [disks and springs](deposits.md), [ice and snow](freeze.md), [live neighborhoods](neighborhood.md) and [postprocessing](postprocess.md) |
| Creating a new world's settings | [Fresh metadata](fresh-save.md), [initial spawn](spawn.md) and [bonus chest](bonus.md) |
| Multiple worlds, command workflows, recovery and local IPC | [Job management](job-management.md) |
| [Generation targets](selection.md#generation-targets) | Use the selected outline for full terrain, support records, spawn and readback. |
| Parallel generation inside one world and dimension | [Shared CPU pool](scheduler.md), [traversal](traversal.md) and [single-world scheduling](generation-pipeline.md#parallel-generation-within-one-world) |
| Selection, traversal, neighborhood dependencies and stage ordering | [Selection geometry](selection.md) and [generation pipeline](generation-pipeline.md) |
| Measurement, fairness, memory and realistic workloads | [Performance plan](performance.md) |
| Running the current black-box tests and qualifying the release | [Testing guide](testing.md) |
| What stock Minecraft did in six runs | [26.4 pilot report](vanilla-26.4.md) |

## What exists

| Component | Responsibility |
|---|---|
| [Rust library](../../crates/crabgen-app/src/lib.rs) | Validate square bounds, convert blocks to inclusive chunk ranges and count intersecting chunks. |
| [Game profiles](../../crates/crabgen-app/src/profile.rs) | Bind coverage to a dimension, version and resolved vanilla seed and settings. |
| [CLI](../user-guide/commands.md) and [egui](../../crates/crabgen-gui/src/lib.rs) | Plan nine shapes, create individual saves or [concurrent batches](scheduler.md#concurrent-world-creation), list versions, benchmark terrain, inspect metadata and verify records. |
| [Fresh generation record spool](spool.md) | Stage and resume a deterministic record stream and verify the packed stores. |
| [Bounded fresh generation](streaming.md) | Inspect placement order, working memory and when a chunk is ready to save. |
| [Rustolia terrain adapter](rustolia-26.3.md) | Trace a baseline player request, compare the isolated 26.3 inputs and preserve duplicate postprocessing events. |
| [26.3 stopped save comparison](live-save-26.3.md) | Use the stock server to inspect full chunks after loading, freezing and saving. |
| [26.3 terrain comparison](terrain-26.3.md) | Compare two 512-block squares and their [ordered updates](terrain-updates.md). |
| [26.3 forest placement](forest-26.3.md) | Compare opposite source orders on the same carved neighborhood and track the first changed tree candidate. |
| [26.3 structure controls](structures-26.3.md) | Compare [trial chambers](trial-26.3.md), [mineshafts and ocean ruins](selected-structures-26.3.md) with stock owner tags, references and carved terrain. |
| [26.3 postprocessing and activation](activation-26.3.md) | Trace a full chunk across promotion and compare ordered neighbor reads, writes and tick queues. |
| [Stock 26.3 terrain](reference-26.3.md) | Reproduce carved Overworld chunks, ordered updates and both status graphs. |
| [Chunk dependencies](chunk-dependencies.md) | Inspect stages and saved records for a direct full request and a forced ticket. |
| [Inherited settings](inheritance.md) | Read and fingerprint saved options and the active dimension's clock-adjusted difficulty. |
| [Expanding a stopped world](expansion.md) | Inherit inputs and fill missing terrain after approval. Check supported partial transitions and repeat behavior. |
| [Expansion inputs](expansion-inputs.md) | Validate selected records and fingerprint the region inventory for the target and support area. |
| [Expansion checkpoint](expansion-ledger.md) | Commit ordered groups and reconcile interrupted expansion receipts under one session. |
| [Missing region slots](append.md) | Validate and publish one group of new terrain, entity and POI records while retaining existing full chunks. |
| [Stopped-world maintenance](maintenance.md) | Preview, approve and recover a trim or compaction. Check retained streams on a stock copy. |
| [Group transactions](journal.md) | Coordinate recoverable edits to one region across terrain, entities, POIs and sidecars. |
| [Difficulty and structure residents](difficulty.md) | Apply fresh local difficulty during monument and template placement, including Nether bastions and [mounted zombies](riders.md). |
| [Stopped-save sessions](session.md) | Validate the 26.4 writer profile and exclude overlapping Java and Rust writers. |
| [Read-only inspection](inspection.md) | Inventory saved stores, classify selected terrain and report corrupt, unsupported and orphaned records. |
| [Save reader](../../crates/crabgen-app/src/save.rs) | Read stock save metadata, check sections and [decode palettes](../../crates/crabgen-app/src/palette.rs). |
| [NBT](../../crates/crabgen-nbt/README.md) | Read and write bounded binary data and compressed world metadata. |
| [Anvil](../../crates/crabgen-anvil/README.md) | Validate and create regions, read payloads, edit or compact individual regions and recover interrupted edits. |
| [World generation primitives](../../crates/crabgen-worldgen/README.md) | Reproduce Java random streams, positional seed derivation and [noise samplers](../../crates/crabgen-worldgen/NOISE.md) with numeric reference tests. |
| [Version data](../../crates/crabgen-data/README.md) | Verify and load the pinned offline inputs and resolve [block states](../../crates/crabgen-data/BLOCKS.md). |
| [In-memory engine](engine.md) | Inspect both status graphs and drive the [26.3 provider](../../versions/java-26-3/src/lib.rs) with host-owned workers and neighbors. |
| [26.4 provider](../../versions/java-26-4/src/lib.rs) | Generate terrain and biomes for all three dimensions, with four Overworld presets. See individual probes for later stages. |
| [Climate lookup](../../crates/crabgen-worldgen/CLIMATE.md) | Select a parameter row from six sampled climate values, including order-sensitive ties. |
| [Vanilla controller](../../test/vanilla/vanilla.py) | Drive fresh stock servers from the console in normal or frozen mode. |
| [Save comparator](../../test/vanilla/compare.py) | Decode and compare the saved data for the requested coordinates across vanilla trials. |
| [Historical HTML prototype](planner.html) | Explore early controls in a browser. Its sample command and diagram are historical design ideas only. |

## User interfaces

The headless CLI and [optional desktop](../user-guide/README.md#desktop-app)
call the same [application actions](../../crates/crabgen-app/src/action.rs). Plans, creation, batches, benchmarks,
inspection, verification and version listing use shared typed requests and
reports. The desktop resolves a random seed once per field. Its
[command formatter](../../crates/crabgen-app/src/command.rs) emits the numeric
value and quotes paths for the local shell. It never executes shell commands.

The desktop runs one action at a time on a coordinator thread. A batch
can generate several worlds concurrently in one worker pool. Each world
has one progress snapshot and a cancellation signal. Cancellation is cooperative.
Verification reports full terrain records read, then finishes checks on the
optional stores. Batch reports retain the outcome of every job, including
cancelled worlds.
There is no persistent job owner or IPC yet. The HTML prototype is historical.

The first release focuses on forms, job controls, status and diagnostics.
Maps, graphical previews and alternative traversal patterns are out of scope.

## Working on the project

Read the [engineering standards](../../AGENTS.md) for the required Rust checks.
Use the [testing guide](testing.md) to repeat the vanilla experiment. Keep
generated worlds and local server distributions outside Git.

[Documentation index](../README.md) · [User guide](../user-guide/README.md)
