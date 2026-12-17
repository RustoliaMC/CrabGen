# CrabGen integration contract 0.2

This is the authoritative external specification for Rust hosts using
[`crabgen-engine`](../../crates/crabgen-engine/src/lib.rs). See the
[calling guide](engine.md) for examples. Contract 0.2 describes a synchronous,
in-memory generator with **partial coverage**. A Rustolia maintainer can use
it for fresh Java 26.3 normal Overworld terrain today. A complete, deliverable
world still requires later work listed below.

The matching stock Java Edition release is the behavioral reference. Preserve
its arithmetic, traversal, random draws, duplicate events and scheduling quirks.
A successful comparison on one seed establishes that case only. Reject a
request outside the admitted profile or keep its work pending. Never switch
release, generator or algorithm on a failed invocation.

| Integration question | Reference |
| --- | --- |
| What can I schedule and how do I retry? | [Capabilities](#discovering-capabilities), [failure categories](#failures-and-retry) |
| How do I create a world and schedule work? | [Binding](#installation-and-binding), [dependency graph](#releases-and-dependency-graph), [live requests](#live-requests-cancellation-and-publication) |
| What can I read, write and install? | [Layouts](#coordinates-and-ordering), [operations](#operations), [activation](#activation-and-pending-ticks) |
| What changes when Rustolia upgrades? | [Stability](#public-api-stability-before-10), [ownership](#rustolia-ownership-and-migration), [revision evidence](#revision-evidence) |

## Installation and binding

Use one direct dependency. Pin a full commit and retain the Cargo lockfile.
The following 0.2 revision includes [experimental private recovery](#recovering-private-feature-columns)
and the [engine-only reference consumer](engine.md#reference-consumer). The
[qualification report](contract-validation-26.3.md) distinguishes the
first 0.1 pin from the subsequent cache and ordering additions. Read the
[0.2 migration notes](#upgrading-from-01-to-02) before changing a 0.1 pin.
Upgrade the dependency, lockfile and consumer together.

```toml
[dependencies.crabgen-engine]
git = "https://github.com/RustoliaMC/CrabGen.git"
rev = "561091f0d814ea7b7954603e3b71d732123d4096"
default-features = false
features = ["java-26-3"]
```

The library uses Rust 2024. Both `java-26-3` and `java-26-4` compile by
default. The 26.3 feature gates the structure operations, `feature_263`,
`activation` and `activation_263`. The host needs no dependency on provider,
CLI, GUI or save crates.
The Git package is unpublished on crates.io.

1. In the matching CrabGen checkout, follow the [version data guide](version-data.md).
   Use Python 3.10+, JDK 25 and your local stock bundle at
   `test/vanilla/vanilla26.3server.jar`. Keep the bundle and derived reports
   private. Run these commands once for a new cache.

   ```sh
   python test/vanilla/prepare_data.py --version 26.3 --reports
   python test/vanilla/prepare_data.py --version 26.3 --verify
   ```

2. Before dispatch, open `test/runs/data-dev/26.3` with
   `open_data(path, "26.3")`. This verifies the release and the complete
   cache including reports. The original `DataPack::open_for(path, "26.3")`
   also accepts reports-free data for inspection. Binding still requires
   reports. For 26.4 substitute its exact release,
   bundle and cache. `DataPack::open` selects 26.4 only. Validate `version()`,
   `data_version()` and `has_reports()` against the compiled profile and
   host registry. Keep the verified input `fingerprint()` with the binding.
   It identifies the cache contents, independently of seed or world identity.
   No JVM is needed during generation.
3. For Rustolia's current adapter, also prepare its own snapshots with
   `scripts/start-rustolia.sh --prepare-only`. Set `CRABGEN_DATA_263` to
   the absolute cache directory or place it as `crabgen-26.3` beside the
   resolved `vanilla.bin`. The remaining host stages still consume those
   snapshots.
4. Match the world's actual settings. Call
   `World::normal_overworld(WorldId(instance), release, seed, &data)` for
   structures disabled or `World::normal_overworld_with_structures` with
   the same arguments for enabled 26.3 generation. `instance` is a host
   `u128` identifying this world lifetime and `seed` a signed `i64`.
   `World::binding()` exposes `id`, `profile`, `seed`, `generate_structures`
   and `fingerprint`. On unload or rebind invalidate all cached relationships.
5. Build translations once from `World::blocks()` and `World::biomes()`.
   The bound world owns its generation data. The cache handle may be dropped.
   Share the immutable world, for example via `Arc<World>`. Create a
   `World::worker()` per active caller. Each `Worker<'_>` borrows that world
   and has exclusive scratch during a mutable call. Reuse it across requests.
   Never share one scratch instance concurrently.

### Registry identity

For blocks, require `BlockRegistry::is_for(&data)`, matching DataVersion and
complete state coverage. Rustolia checks equal `state_count()` and constructs
a bijection. For each engine index use `state(StateId::new(index))` and match
`name()` plus **all** `properties()`, including defaults. Build an inverse
for activation reads. Reject missing states, aliases, duplicate destinations,
unknown properties and out-of-range IDs. `StateId::get()` exposes a local
`u16`. Constructing this wrapper does not validate the state. Use `state_id`
for exact property resolution and `default_state` only when the operation
actually requests a default.

Translate `Biomes::names()` in iterator order by namespaced biome key.
Index that table with `BiomeId::index()`. `Biomes::id` and `name` resolve
within this binding. Numeric IDs cannot be copied between registries.
Apply the same key discipline to structure and tick kinds. Retain the
translation revision with every staged result.

## Releases and dependency graph

| Java | DataVersion | Executable at the audited engine revision |
| --- | --- | --- |
| 26.3 | 5023 | Fresh normal Overworld quart biomes and carved terrain with structures off or on. With structures on, starts and references for 18 sets. Limited activation and experimental structure-free feature ordering. |
| 26.4 | 5136 | Fresh normal Overworld with structures off through the noise biome operation. The standalone application's later provider calls are outside this engine API. |

Exclude edited inputs, legacy blending, upgrades, custom generation data,
other presets and dimensions from these operations. Already saved full
chunks remain host-owned. A version with a queryable status graph can still
lack an executable operation.

`PROFILES` lists compiled profiles. `profile(release)` matches an exact string.
Use `Profile::status` with `Stage::name()` for namespaced statuses and
`Profile::satisfies` for admission. `Profile::generation` is ordered.
`Profile::step(stage)` returns an optional `Step`. Its `target` is the
requested status. Index `direct` by chunk distance
`d = max(abs(dx), abs(dz))`, or use `required([dx,dz])`. `inputs()` enumerates
relative offsets including the center when required, **Z varying fastest**.
Expand dependencies recursively for a fresh request. `writes` bounds block
writes only. Metadata, light and residents have separate ownership.

| Target | 26.3 direct minimum | 26.4 direct minimum | Block write radius |
| --- | --- | --- | --- |
| Empty | None | None | None |
| StructureStarts | Center Empty | Same | None |
| StructureReferences | d 0–8 StructureStarts | Same | None |
| NoiseBiomes | Absent | Center StructureReferences, d 1–8 Empty | None |
| Biomes | Center StructureReferences, d 1–8 StructureStarts | d 0–1 NoiseBiomes | None |
| Terrain | d 0–1 Biomes, d 2–8 StructureStarts | Center Biomes, d 1–8 StructureStarts | 0 |
| Features | d 0–1 Terrain, d 2–8 StructureStarts | Same | 1 |
| InitializeLight | Center Features | Same | None |
| Light | d 0–1 InitializeLight | Same | None |
| Spawn | Center Light, d 1 Biomes | Center Light, d 1 Features | None |
| Full | Center Spawn | Same | None |

The host must establish these prerequisites before advancing a status.
A pure sampler may need fewer arguments. The graph also cannot prove that
all neighboring feature writers have finished. Activation has a separate
read and commit protocol below.

## Discovering capabilities

Call `world.capabilities()` after binding and before dispatch. This
allocation-free value describes one fixed binding. `profile()` gives the
exact release, data version and generation graph. `dimension()` and
`preset()` return `Dimension::Overworld` and `Preset::Normal`.
`structures()` returns `StructureMode::Enabled` or `Disabled`.
`quart_stage()` labels the unzoomed volumes returned by the worker.

| Query | 26.3 without structures | 26.3 with structures | 26.4 without structures |
| --- | --- | --- | --- |
| `terrain_inputs()` | `Fresh` | `FreshWithReferences` | `Unavailable` |
| `stage(StructureStarts)`, `stage(StructureReferences)` | Unsupported, implicit empty sets | Executable | Unsupported |
| `stage(NoiseBiomes)` | Unsupported, absent | Unsupported, absent | Executable |
| `stage(Biomes)` | Executable | Executable | Unsupported |
| `stage(Terrain)` | Executable | Executable | Unsupported |
| Other stages including `Features`, light, `Spawn` and `Full` | Unsupported | Unsupported | Unsupported |
| `support(Operation::FeaturePlan)` and `support(Operation::FeatureRecovery)` | Executable by the experimental host planner | Unsupported | Unsupported |
| `support(Operation::Activation)` | Partial | Partial | Unsupported |

`stage(s)` is shorthand for `support(Operation::Stage(s))`. A stage
can be absent from the graph or present but unavailable for execution.
Use `profile().step(s)` to distinguish these cases. A 26.4 binding with
structures enabled cannot be constructed through this contract.

- `Support::Executable` means a typed call exists under the listed
  prerequisites. Runtime validation of data, neighborhoods and ordering
  still applies. A successful plan does not execute feature algorithms.
- `Support::Partial` admits a bounded attempt with explicit deferral.
  A host accepting partial activation must retain every unresolved mark.
- `Support::Unsupported` excludes this request. Do not dispatch it.
  `require(operation)` accepts only executable operations, so it also
  rejects partial activation when complete coverage is mandatory.

`TerrainInputs::Fresh` and `FreshWithReferences` both require original,
unmodified data from the same binding. Workers accept the exact supplied
volume order or can regenerate pristine dependencies internally. The
second mode additionally requires validated references for that target.

## Coordinates and ordering

- `ChunkPos(x,z)` holds absolute `i32` chunk coordinates. Convert blocks by
  floor division by 16 and Euclidean remainder, so block −1 is chunk −1,
  local 15. For each axis the engine envelope is
  `−1_875_000 + r <= coordinate < 1_875_000 − r`. Allow radius 0 for starts,
  8 for references and quart sampling, 9 for terrain. Check each operation
  including border sources. Never clip a required neighborhood.
- `start_window()` enumerates 17 × 17 owners. `biome_window()` enumerates
  3 × 3. Both run northwest to southeast with **X varying fastest**, centers
  at zero-based indices 144 and 4. Feature windows use the latter layout.
- Absolute positions are `[x,y,z]`. The normal Overworld has 24 sections,
  section Y −4 through 19. For block Y −64 through 319 and local X,Z 0–15
  the 98,304-element engine index is `x + 16*z + 256*(y + 64)`.
  Rustolia's carved layout uses `(x + 16*z)*384 + y + 64`. Transpose the
  blocks, zoomed biomes and flags together.
- Section arrays start at the bottom. For unzoomed quarts each section
  contains 64 entries indexed `qx + 4*qz + 16*qy` with local axes 0–3.
  A postprocessing mark is a 12-bit `u16` offset
  `x | (y << 4) | (z << 8)` using local block axes 0–15. Within each section
  retain insertion order, duplicates and marks on subsequently replaced cells.

## Operations

All calls use private worker scratch or shared immutable rules. Borrowed
inputs must remain stable through the call. Returned generation values are
owned, except for views and iterators borrowing a named owner. They may
outlive the worker. Retain the original world instance for later operations.
Volumes, starts and references cannot cross two distinct world instances
even when their public bindings compare equal. The host must associate
plain arrays, IDs, marks and
callback data with the same instance and revision itself.

### Structure starts, references and terrain influences

1. For an enabled 26.3 world call `World::structure_starts(owner)` for the
   Empty owner. It reads bound data and returns an owned `StartChunk`.
   Check `position()` and retain the ordered `starts()` slice, including
   a successful **empty** list. Missing, failed and empty are distinct.
   A `Start` exposes `id()`, `chunk()`, inclusive `bounds()` and a pre-placement
   `tag()`. Later piece progress can change that tag. The call writes no
   neighbor. Independent owners may run concurrently.
2. Supply one borrowed `StartChunk` per `target.start_window()?` entry to
   `World::structure_references(target, &owners)`. All 289 must match the
   target window and binding. Commit only the target's `References` after
   validating owner revisions. `position()` identifies the target.
   `entries()` contains packed owner lists per ID in saved order, X in the
   low 32 bits and Z in the high 32 bits. Preserve signed coordinates.
   Map key order has no density or placement semantics.
3. `References::density([x,y,z])` samples the resulting influence within
   this target. With several terrain-adjusting IDs the default call fails
   on ambiguous traversal. Supply every adjusting ID exactly once in an
   observed order to `structure_references_in_order`, or use
   `structure_references_if_invariant`. The latter checks up to three
   adjusting IDs by permutation, retaining owner order within each ID.
   It accepts identical inputs or bit-identical density throughout the
   target. Otherwise require a verified order. This proof applies only
   to terrain. For an observed traversal call
   `World::structure_adjustment_ids(target, &owners)` on the same validated
   289 owners. The result borrows the owners. Retain the first visit to each
   required ID in traversal order and verify that all were seen. Multiple
   starts can share an ID and many families have no effect on terrain.
   Never use the returned set's sort order for generation.
   See [mixed adjustments](selected-structures-26.3.md#mixed-adjustments).

For structures disabled, the host can satisfy the graph with known-empty
starts and references. Use the structure-free terrain calls. Never substitute
empty results for incomplete enabled owners.

### Quart biomes and lookup

`Worker::biomes(pos)` samples only the target, using the bound seed and
climate data. Validate `QuartChunk::position()`, `binding()` and the 24
`sections()`. Install just the status returned by `World::quart_stage()`
once its graph prerequisites hold. This is `Biomes` on 26.3 and
`NoiseBiomes` on 26.4. The latter still requires a subsequent neighborhood
step before the Biomes status.

For current host feature filters use `BiomeZoom::java_26_3(seed)` on 26.3.
`BiomeZoom::new(seed)` uses 26.4 arithmetic. `source(block)` returns an
absolute quart coordinate. Clamp quart Y to −16 through 79 **after**
selection when indexing this volume. `section([cx,sy,cz], lookup)` reads
a 6 × 6 × 6 quart neighborhood including one quart of padding and returns
4,096 X-fast, then Z, then Y values. Supply the same immutable quart revision
throughout. Neither call advances a chunk status. Rounding changes can
[select a different quart](terrain-26.3.md#biome-zoom-reference).

### Terrain through carving

On 26.3, pass nine `&QuartChunk` values in `biome_window()` order to
`Worker::terrain(pos, quarts)` or, for enabled structures,
`terrain_with_references(pos, quarts, &links)`. Use `fresh_terrain(pos)`
or `fresh_terrain_with_references(pos, &links)` only where all quart
dependencies are pristine and may be sampled internally. The latter still
requires the correct target references. Wrong positions, bindings or
structure mode invalidate the call.

One successful `Terrain` owns the center's results. Install them together.

| Field | Meaning and host obligations |
| --- | --- |
| `chunk.position`, `chunk.blocks`, `chunk.biomes` | Target coordinates, registry-local carved block states and per-block zoomed biome IDs in engine volume order. No placed structures or features. |
| `quarts` | Center's unzoomed biome volume. Keep it for later lookup and storage. |
| `heights` | `Heightmaps::get(Kind)` for `WorldSurface`, `OceanFloor`, `MotionBlocking` and `MotionBlockingNoLeaves`. `Kind::ALL` and `key()` identify the maps. `relative()` has 256 values indexed `x + 16*z`, first-free height 0–384 above −64. `first_available(x,z)` gives absolute Y, −64 if empty. `packed()` provides the packed map. Retain both [generation heights](feature-order-26.3.md#generation-heights-after-neighboring-feature-writes) for fresh `WORLD_SURFACE_WG` and `OCEAN_FLOOR_WG` queries. Update separate live heights after mutations. |
| `updates` | Authoritative `[Vec<u16>; 24]` of ordered [postprocessing events](terrain-updates.md). Append subsequent feature marks in generation order. |
| `chunk.updates` | Per-block membership flags. Installing them again as events would duplicate work. |

### Features, structure placement and decoration

**Partial, 26.3 only.** The [feature planner](../../crates/crabgen-engine/src/feature_263.rs)
orders structure-free callbacks on the caller's data. A source needs the
Features row of the graph, including all prior writes it can observe.
One source can read and mutate the nine columns of its 3 × 3 window.
Adjacent sources can observe each other's earlier changes. Replaying only
a target's direct writers on pristine terrain can lose preceding history.

Reserve the fresh terrain margin of nine chunks on each axis, plus one
for a feature source and another for a complete destination. Each source
coordinate must be in −1,874,990 through 1,874,989 inclusive. Complete
targets use −1,874,989 through 1,874,988. `PlanError::Bounds` rejects
an impossible source before any loader runs. `check_target` rejects
targets outside the complete range even if some writers are present.

- `feature_263::FeaturePlan::new(&sources)` takes a nonempty, unique,
  host-supplied source order. `inputs()` lists the union of windows in first-use
  order. `execute(load, place)` loads each private `T` once and presents
  batches of disjoint `FeatureWindow` values. For each `source()`, access
  `columns()` in X-fast order. Finish the batch before returning. Overlaps,
  including indirect conflicts, retain source order. Only disjoint work
  without other shared effects may run concurrently.
- Success returns `Vec<(ChunkPos,T)>` in input order, **including incomplete
  border columns**. `check_target` verifies the nine direct writers only.
  The caller must validate earlier history, keep all side effects inside
  staged values and preserve the updated border for future visits.
- `FeatureStep::new(&sources, read)` continues an existing history. Read
  `Writers` for every receiver from one snapshot. Use `default()` only
  for proven pristine columns. `from_bits` rejects unknown bits. `bits()`
  numbers the nine sources relative to the receiver, northwest bit 0
  through southeast bit 8, X fastest. Record every visit even when no
  block changes. A mask alone cannot reconstruct a column.
- `read_set()` includes observations even for unchanged columns.
  `source_count()` counts new visits. Load `inputs()` from those same
  revisions and prior masks. `execute` returns `Update { position, writers,
  value }` for touched columns. A fully repeated request returns no updates.
  Require `check_target` and `Writers::is_complete()` for completed receivers.
  Revalidate the entire read set. Commit all values and masks atomically.
  Missing or inconsistent history, cancellation or a failed callback
  discards the attempt.

The planner supplies neither placements nor a choice of stock source order.
A complete engine operation must resolve structure starts, references,
piece progress and shared placement order, then interleave placements and
decoration in version order. Its result must include all affected blocks,
height changes, structure records, block entities, initial entity descriptions,
ordered marks and pending ticks. Track progress even on visits with no
block writes. Include every affected owner and its revision in one commit.
The current structure-free planner provides no synchronization for shared
piece state.

#### Recovering private feature columns

Use `Operation::FeatureRecovery` only on a fresh, structure-free Java 26.3
binding and check `capabilities().require(...)` before admission. This
experimental operation restores privately staged data for host callbacks.
It does not implement the vanilla Features stage.

1. Keep an ordered record of **accepted** sources from pristine terrain.
   Append `FeatureStep::accepted_sources()` in order in the same atomic
   commit as its updates. The slice excludes previously committed visits
   and includes new visits with no block changes. Do not record dispatch,
   completion, canceled work or the order of disjoint batches.
2. Bind that record to stable save identity, release, settings, seed, data
   fingerprint, placement implementation and host revision. The host owns
   integrity, persistence, independent per-receiver masks and any eviction
   policy. A mask cannot establish the order of two overlapping writers.
   Missing order, an invalid checkpoint or unreproducible callbacks rule
   out this recovery path. Never infer the order from a final block image.
3. Pass the verified prefix and unique, nonempty receiver list to
   `feature_263::RecoveryPlan::new(history, requested, limits, read)`.
   `RecoveryLimits` caps prefix length (`max_history`), replay visits
   (`max_sources`) and distinct loaded columns (`max_inputs`), including
   pristine targets. The host separately budgets bytes, scratch, worker
   time and pending outputs. Invalid windows, duplicates and exceeded
   limits fail before reading masks or loading data.
4. Scanning backward, select any earlier source that could have read or
   written a needed column. Include all nine of its inputs recursively.
   `sources()` returns that subset in forward order. `read` supplies an
   independent `Writers` snapshot for each required column. Check against
   the **whole** prefix, even for columns used only as scratch.
   `read_set()` lists each observation once, requested receivers first.
5. `execute(load_pristine, place)` loads the original terrain of each
   required position exactly once on success. Restore the generation
   heights, biomes, terrain marks, state flags and other immutable inputs.
   Execute every supplied callback once per attempt under the same window
   rules as `FeaturePlan`. All reads and effects must depend only on the
   nine columns and reproducible inputs, including the original random
   streams and phase-specific observations. Do not use current light,
   worker completion order, plugin callbacks or published chunks as inputs.
6. Success returns one `Update<T>` per requested receiver in request order.
   This can include pristine, partial and complete private values. Incidental
   columns may be missing later writes and are discarded. Revalidate the
   complete read set, ordered prefix, host revisions and demand before
   replacing any private value. An error or stale check discards the whole
   attempt. **Never** append a replay to the log, deliver it to a player,
   fire callbacks externally or reschedule the reconstructed tick requests.

`RecoveryError::Empty`, `Duplicate` and `Limit(RecoveryLimit)` require
corrected inputs or budgets. A limit names `History`, `Sources` or
`Inputs`. Do not truncate the prefix. `Plan` retains the original
`PlanError`. `Read` retains the failing receiver and cause. `Conflict`
identifies the stale receiver and both masks. Use `class()` to route
these errors and `RunError` for execution failures. See the
[recovery example and measured orders](engine.md#recovering-an-evicted-boundary).

#### Rotation helper

One temporary helper, `iceberg_rotation(angle)`, returns `(cosine,sine)`
for radians in [0, 5π/2], and two NaNs outside it. Retain both random draws
forming the double and reuse the pair for that rotation. Reject invalid
angles. This helper alone does not place icebergs.

### Generation lighting, population and finalization

These are required boundaries for future engine operations. Contract 0.2
has no public executor for these statuses. Use the graph above and these
minimum publication conditions when implementing them.

| Stage | Stable inputs and order | Required isolated output and commit |
| --- | --- | --- |
| InitializeLight | Center Features with completed incoming writes, final state opacity, emission and geometry | Center light sources, section occupancy and initialization state. Invalidate on a relevant mutation. |
| Light | Initialized center and eight neighbors with all contributing light dependencies stable | Section sky and block light, including boundary sections, with validity metadata. Validate every contributing revision and install only the declared affected sections together. No block changes. |
| Spawn | Lit center and profile-specific ring. Use resulting terrain, biomes, structures, settings and version-specific random order | Ordered initial residents and associated generation effects. Check entity identities, groups and destination ownership. Reconcile structure-created residents exactly once. Instantiate live entities only on host admission. |
| Full | Center Spawn and all required generation effects accounted for | Coherent chunk status, structure progress, blocks, heights, biomes, light, block entities, residents, queues and outstanding marks. Validate completeness and all dependencies before promotion. A saved full chunk can still carry postprocessing work. |

### Activation and pending ticks

For 26.3, prepare `World::activation_planner()` once per world. Share the
immutable `activation::Planner` for that binding. Its `transition_window`
accepts the same inputs as the window operation below. Earlier host pins
use `activation_263::Rules::load(world.blocks())` and provider-specific errors.
Both support a verified subset of fresh postprocessing. Provide the full
ordered marks, at most 98,304 per column. Read absolute
positions from the same decorated snapshot, including a one-block border.
The `read` callback returns `Option<StateId>` and `pending(kind, position)`
tests the original queues. Where required, `raw_light` returns maximum sky
and block light in 0–15 without time or weather attenuation. Preserve and
recheck all dependencies of that light. When sampled, `None` means
`IncompleteNeighborhood`. A value above 15 is `InvalidInput`. An
unsupported survival rule remains `Unsupported` even with valid light.

| Operation | Scope and result |
| --- | --- |
| `Rules::plan` | One column, queue-only `Plan`. Cases requiring writes must remain pending. |
| `Rules::transition` | One column, supported replacements and queues in a `Transition`. |
| `Rules::transition_with_light` | Same, with light-dependent marked mushroom survival. `mushroom_survives` is a limited support predicate. `None` means unknown. |
| `Planner::transition_window`, `Rules::transition_window` | One to nine distinct `Column { chunk, marks }` fitting a 3 × 3 square. Visit in supplied order, bottom section first, then insertion order. A private overlay exposes earlier changes to later visits. Include a mark-free receiver when a callback needs it. |

Supported examples include [confined fluids and falling blocks](supports-26.3.md),
[wet lichen](wet-26.3.md), [dry face loss](lichen-26.3.md),
[marked mushrooms](mushroom-26.3.md), [magma bubble callbacks](bubble-edge-26.3.md)
and a [single enclosed water opening](water-26.3.md). These controls do
not imply general shape updates or fluid simulation.

`Transition::changes` is an ordered list of `Change { position, before,
after }`. Verify the expected states against the staged image in sequence.
`Transition::queues` is a `Plan`. Preserve prior queue entries including
delay and priority. Route each accepted `Tick` by absolute destination
while retaining order. `Plan::attempts` counts even rejected duplicates.
`Tick::order` records relative sub-tick order across the entire attempt.
When installing directly into a live scheduler, reserve all attempts and
retain gaps. The first request per `(kind, position)` wins, including
earlier pending keys. The vanilla save format preserves accepted list
order per destination and queue but has no field for those gaps.
Rustolia currently checks the attempt sequence, appends accepted saved
rows and assigns consecutive orders when unpacking them. Reopening a
save cannot recover the relative sub-tick order of equal deadlines across
destinations. Qualify live dispatch separately from frozen queue equality.

Use `activation::Kind::id()` and `delay()`. `Gravel` and `Sand` are
block requests at delay 2, `BubbleColumn` a block request at delay 5.
`Water` and `FlowingWater` are distinct fluid keys at delay 5. Add accepted
ticks at normal priority. Do not execute them in generation.

On `Error::required_destination()` returning a position (the earlier
`activation_263::Error::Destination`), acquire the receiver and replay from
the original snapshots in the correct order if the expanded transaction
still fits. Missing inputs, unsupported transitions or an unrepresentable
window leave all marks, queues and blocks intact. On success commit every
change, appended request, height or light invalidation and consumption of
the supplied marks as one operation. An empty accepted queue can still
require consuming marks. A read-only border grants no permission to write.

## Live requests, cancellation and publication

1. **Admit demand.** The host chooses priority, requests tickets and expands
   the dependency graph. Record the binding, operation, target, request
   generation, holder identities and all input revisions, including queues,
   light, boundary reads and feature history. Pin immutable snapshots and
   budget private storage. Missing demand or prerequisites stop dispatch.
2. **Dispatch off the owner.** Run the synchronous call on a host worker.
   Generation creates no pool, waits for no ticket, opens no save, runs no
   simulation and publishes no result. Host callbacks must avoid waiting
   for work dependent on this worker or on an owner lock. Share only
   completed immutable inputs. Concurrent callers can combine duplicate
   misses if their input identity matches.
3. **Stage privately.** Translate and validate coordinates, lengths, registry
   IDs, state preconditions, queue keys and all destinations. Keep callback
   side effects inside the result. Cancel before dispatch, between calls or
   by a failing placement callback. An in-flight worker can finish after
   cancellation. Its result then has no authority to commit.
4. **Recheck with the owners.** Under host coordination, verify demand and
   this attempt's right to publish. Compare every holder identity, world
   lifetime, stage and revision with the read snapshot, including unchanged
   neighbors. A replacement holder at the same coordinates is a new owner.
   Reject a stale dependency, plugin edit, lost race or invalidated light.
5. **Commit once or discard.** Install one atomic set of destination images
   and effects. Include border history, stage progress, tick order, updated
   marks and required invalidations. Prevent observers from seeing a prefix.
   Only after that commit may Rustolia publish packets, run live callbacks,
   instantiate residents or persist the result. A later save failure requires
   retrying persistence of the committed revision. Never regenerate that
   revision solely to retry a save.

Every failed attempt leaves its original inputs intact. Release reservations.
For a retry, reacquire the complete dependency set under current demand,
replay in the required order and repeat the validation. Never merge part of
a discarded attempt with a newer result. Retain typed errors and context
including binding, target and operation.

## Failures and retry

Use `Error::class()`, then `ErrorClass::retry()`. Keep the full error
as the source when wrapping it. Match categories for control flow and
record the operation, world and affected coordinates for diagnosis.
Classifying a failure neither retries it nor authorizes a fallback.

| Error class | Example | Retry guidance |
| --- | --- | --- |
| `InvalidInput` | Wrong reports or binding, misordered volumes, invalid offsets, duplicated manager IDs | `CorrectInput` before dispatch |
| `Unsupported` | Unsupported release, disabled structures, incomplete operation coverage or a deferred activation shape | `Stop` and retain unresolved work |
| `StaleDependencies` | Inconsistent writer history or a lost host revision check | `Refresh` every affected snapshot and check demand again |
| `IncompleteNeighborhood` | Missing references, fewer than 289 owners, absent read or required destination | `CompleteInputs` and replay the entire transaction |
| `AmbiguousOrder` | Multiple possible terrain manager orders | `ResolveOrder` with an observed traversal or a verified invariant computation |
| `GenerationFailure` | Evaluation failure or host callback error | `Stop` and inspect the error chain |

Cache errors from `open_data` use the same classes. Match
`Error::Data(DataError::VersionMismatch { .. })` for a cache from another
release. Corrupt data, missing reports and release mismatches require
corrected input. An unsupported release is rejected before opening files.
Filesystem I/O failures preserve the path and cause and require inspection
(`GenerationFailure`). For a direct `DataPack::open_for` call, use
`Error::from` on its `DataError`. On supported terrain and reference calls,
invalid target geometry takes precedence over missing neighbors.

A foreign binding is a caller input error. The engine cannot detect a
host replacing a holder between execution and acceptance. The host
classifies that case as stale even if the library call succeeded. If
demand has disappeared, discard without retry. The experimental plan,
history and run errors also expose `class()`. A canceled host callback
retains its own source error. Distinguish explicit cancellation from
other callback failures there. Match non-exhaustive types conservatively.

## Public API stability before 1.0

`CONTRACT_VERSION` identifies the Rust integration contract, independently of
the package version, Java release, DataVersion and cache fingerprint.
Capability coverage and API stability answer different questions. A
supported request interface may explicitly report partial coverage.

| Classification | Contract 0.2 surface and migration |
| --- | --- |
| **Supported** | Tested external interfaces described here. `CONTRACT_VERSION`, `PROFILES`, `profile`, `Profile`, `Step`, `Stage`, `Capabilities`, `Dimension`, `Preset`, `StructureMode`, `TerrainInputs`, `Operation`, `Support`, `open_data`, `DataError`, `Error`, `ErrorClass` and `Retry`. The documented binding, registry and coordinate operations on `DataPack`, `BlockRegistry`, `StateId`, `Biomes`, `BiomeId`, `WorldId`, `ChunkPos`, `World`, `Binding` and `Worker`. The documented `StartChunk`, `Start`, `References`, `QuartChunk`, `Terrain`, `Heightmaps` and height `Kind` views. `activation::Planner` and its public request and result records for the declared partial operation. |
| **Experimental** | `feature_263` including `FeaturePlan`, `FeatureWindow`, `FeatureStep`, `Writers`, `Update`, `PlanError`, `RunError`, `HistoryError`, `RecoveryPlan`, `RecoveryLimits`, `RecoveryLimit` and `RecoveryError`. Requires external source history and placement logic. Expect revision as placement and structure progress move into the engine. `Start::tag` exposes only a pre-placement representation. |
| **Transitional** | `BiomeZoom` until a bound lookup covers host use. `iceberg_rotation` until CrabGen places features. The provider-specific `activation_263` module including `Rules`, predicate helpers, record aliases and error variants. Migrate to `World::activation_planner`, `activation` types and engine error routing. |
| **Internal** | Everything else, even if reachable through a re-export. Examples include provider modules, raw cache readers, direct router and sampler construction, `Start::contribute`, internal density inputs and implementation types behind result fields. Use the documented fields without importing their implementation crates. |

Before a breaking change, update the contract version, document the old
and replacement calls, provide migration notes for data and order changes,
update the examples and independent consumer tests, and assess Rustolia
compatibility at its actual pin. Review changed enum variants and callback
requirements even on a pre-1.0 update. Code against typed results and allow
for future non-exhaustive errors. Ship new generation capabilities with
the corresponding contract, declaration, integration tests and matching
stock evidence. Coordinate the host pin and removal of transitional code
with maintainers.

### Upgrading from 0.1 to 0.2

The Java release, cache format, block identifiers and generation algorithms
are unchanged. Pin the new Git revision, refresh the dependency lock,
check `CONTRACT_VERSION == (0, 2)` and run the [independent
consumer](engine.md#reference-consumer) and host tests before deployment.

- A host exhaustively matching the transitional `activation_263::Error`
  enum must handle the new `Brightness { position, value }` variant.
  Prefer the supported `Error::class()` and `ErrorClass::retry()` methods.
  Reject an out-of-range light sample and correct its source. Retain the
  request when light is unavailable. No partial result can be installed.
- Experimental feature planning now rejects the last source ring that
  previously admitted receivers outside the terrain bounds. Reject
  impossible saved writer bits as well. Validate all targets before
  placing or publishing anything. Do not shift a request inward, clip
  its input window or silently synthesize missing neighbors.
- Rustolia `bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b` calls the bound
  planner and checks error classes. Its activation path has no exhaustive
  match on the raw enum and its feature planner calls are test-only.
  This source assessment is distinct from a successful build at a new pin.

## Rustolia ownership and migration

CrabGen owns version-specific generation algorithms and prerequisites.
Rustolia owns tickets, priorities, workers, region concurrency, callbacks
and plugin edits, simulation, live entity activation, networking, registry
translation and persistence. Current exceptions on the
[audited Rustolia branch](https://github.com/RustoliaMC/Rustolia/tree/1646aad23e0237cb2d529ee7faa1cee51015765e/src)
are migration work. Paths below are relative to Rustolia's `src/`.

| Area | Current implementation | Target boundary |
| --- | --- | --- |
| Admission and dispatch | `generation/crabgen.rs` checks bound capabilities at initialization. `generation/live.rs` binds fresh normal Overworld `BiomeFeatures` and `TrialChambers`. `generation.rs` still selects stages and windows. Blending, custom and flat generators, other presets and dimensions use separate host paths outside this contract. | CrabGen declares settings, status dependencies and generation rules. Rustolia validates admission, retains demand and schedules the work. |
| Registry, cache and terrain | `generation/crabgen.rs` opens data, binds the world, translates states and biomes, builds rules and calls the fresh terrain methods. It consumes section quarts, block IDs, flags, ordered marks and the generation ocean floor. `generation/live.rs` and `generation.rs` retain per-generator immutable results. | CrabGen validates version data and generates terrain. Rustolia keeps translations, cache policy, scratch lifetime and revision checks. |
| Biomes and lookup | `generation.rs` uses ready quarts for `generated_biome` but can sample host climate on a cache miss. `terrain/ore/compile.rs` and `terrain/ore/mod.rs` use `BiomeZoom` in bound filters. | CrabGen supplies consistent bound generation and lookup. Rustolia keeps nonblocking access to available results. |
| Structures | `generation/crabgen.rs` caches complete starts including empties and calls `structure_references_if_invariant` for density only. `generation.rs`, `generation/locate.rs`, `terrain/structure/` and `terrain/ore/structures.rs` still plan placement, searches, pieces and saved records independently. | CrabGen owns starts, location rules, references, influences, placement, progress and generation records. Rustolia routes requests and stores the records. |
| Decoration and effects | `generation.rs` and `terrain/ore/mod.rs` replay overlapping sources on host grids. `terrain/ore/common.rs` carries terrain marks forward. `terrain/ore/frost/iceberg.rs` uses the rotation helper. `terrain/ore/vegetation/tree/edges.rs` generates callbacks and pending effects. `terrain/ore/tests/planned.rs` exercises `FeaturePlan` in tests only. | CrabGen determines source dependencies, order, placements, generated block entities, marks and ticks. Rustolia coordinates all affected owners and retains history. |
| Lighting and heights | `lighting.rs`, `lighting/` and `chunk/heightmap.rs` compute host lighting and maps. `play/world/point_light.rs` and `play/world/streaming.rs` supply light reads and delivery. | CrabGen supplies generation lighting and generation heights. Rustolia handles live relighting, edits and delivery. |
| Spawn and residents | `generation.rs`, `play/world/save/spawn.rs`, `play/world/mobs/population.rs` and `play/world/mobs.rs` supply spawn selection, initial population and live admission. | CrabGen selects initial spawn and creates initial population and structure entity data. Rustolia activates and simulates live entities. |
| Activation | `generation/crabgen.rs` and `generation/crabgen/activation.rs` use `activation::Planner` on single and linked images. `chunk/post/activation.rs` and its children validate transitions and stage queues. `play/world/terrain_activation.rs` checks eligible fresh images, groups destinations and coordinates publication. Retained images have a narrower queue-only path. | CrabGen owns generation postprocessing semantics and destination requirements. Rustolia supplies stable reads, validates translations and revisions, commits atomically and executes subsequent simulation ticks. |
| Promotion and storage | `chunk/volume.rs` assembles decorated records, promotes previews and activates block entity records. `play/world/save/` and `play/world/streaming.rs` handle storage and client delivery. | CrabGen returns complete generation records and pending work. Rustolia owns promotion into live holders, plugin hooks, serialization, saves and packets. |

Do not infer complete decoration, structure, queue or activation parity from
a successful carved chunk or a player connection. See the
[host measurements](rustolia-26.3.md), [structure comparison](structure-square-26.3.md)
and [ordered source controls](forest-26.3.md). Remove a host generation
implementation only after its replacement has equivalent public coverage,
stock evidence and host validation.

## Revision evidence

The [qualification report](contract-validation-26.3.md) records the
published revision pair, local edits, tests and outstanding differences.
The initial source audit on 2026-12-17 used local Git objects and
remote-tracking refs. The following distinguishes committed source from
local work. A source audit alone establishes no performance or runtime
validation result.

| Snapshot | Evidence |
| --- | --- |
| Rustolia `877ba35e978e6330399eb906ac867b8157f3ef89` | Both manifest and lock pinned CrabGen `e28bc8dd96114007ea9b79215da74015a2d29290`. The ordered planner was test-only. Local flowing-water edits initially observed against this revision were outside that commit. |
| Rustolia `4f3c5e7fd63f5a49683acb8dff5b8b4cc21fa626` | Clean `feat/crabgen-263` checkout matching its remote-tracking ref at recheck. Manifest and lock now pin `10611aa296e8d83b00310d20d9f1dac0adb00769` with only `java-26-3`. Includes the water validation change. Neither `FeatureStep` nor the new bound activation facade is used by this pin. |
| CrabGen `5d2a0e527afaa7e1580b1d068ccca756d05d9c8e` | Committed feature history API on `origin/feat/feature-history-263`, newer than the host pin. It supplies the earlier operations but predates the contract-specific API. |
| CrabGen `cab770c45538435ad8005f3182e1f5966b0cc81d` | Contract 0.1, bound capabilities, error routing, activation planner and independent consumer. The engine-only consumer also ran against this exact Git source outside the main workspace. |
| Rustolia `1646aad23e0237cb2d529ee7faa1cee51015765e` | Published adapter on `feat/crabgen-263`, pinned to the contract revision above. The [live qualification](contract-validation-26.3.md) records 65 targeted library and 11 non-square live checks. |
| CrabGen `9c319b1d02d116aed787e9d1947768b86523c454` | Additive contract 0.1 update with typed cache admission, structure traversal filtering and validation before publication. |
| Rustolia `1924a04202db6701c33ef645b3ad50746af70e16` | Published 26.3-only pin above. [Follow-up qualification](contract-validation-26.3.md#follow-up-adapter-measurements) covers the local adapter and the corresponding commits, including replacement of a neighboring holder after planning. |
| CrabGen `6ef06cb1c4b2497dff609b6e00a6cb8fd7378382` and Rustolia `d5d1bbfa0431daebc3c7efb8fd3a731aff14902e` | [Contract 0.2 host qualification](contract-validation-26.3.md#contract-02-on-rustolia). The published integration uses the corrected input cache, invalid light classification and a 26.3-only Git pin. |
