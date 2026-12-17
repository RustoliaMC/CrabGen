# Calling the generation engine

[`crabgen-engine`](../../crates/crabgen-engine/src/lib.rs) is a synchronous
Rust library. A host owns the world, pool, request queue, neighbor lifetimes,
cancellation and installation. No stage opens a save, starts a thread, waits
for another ticket or runs game ticks.

Use the [public contract](integration-contract.md) for API guarantees,
the [capability table](integration-contract.md#discovering-capabilities)
for admission and the [error categories](integration-contract.md#failures-and-retry)
to decide whether to retry.

## Reference consumer

The [example host](../../crates/crabgen-reference/src/main.rs) is a small
Rust binary whose [only direct dependency](../../crates/crabgen-reference/Cargo.toml)
is the engine with Java 26.3 enabled. From this checkout run the build
first. Running the binary also needs the [verified data cache](integration-contract.md#installation-and-binding).

```sh
cargo build --locked -p crabgen-reference
python test/integration/check_dependencies.py
```

On Linux set the cache path in the invoking shell.

```sh
CRABGEN_DATA_263="$PWD/test/runs/data-dev/26.3" cargo run --locked -p crabgen-reference
```

On Windows use PowerShell.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
cargo run --locked -p crabgen-reference
```

The consumer checks `CONTRACT_VERSION` against `(0, 2)` before reading
data. See [the 0.2 migration notes](integration-contract.md#upgrading-from-01-to-02)
for error handling and coordinate changes. It opens the verified cache with
`crabgen_engine::open_data(path, "26.3")?`. It validates the sample's
registry lookups and height before installing the result. It prints the
summary only after acceptance.

The example asks for chunk (1022, 1029) on seed 12345 twice, once per
structure mode. It checks the graph and capabilities before dispatch,
uses nine pristine neighbors, deliberately swaps two, then rejects an
obsolete result and recomputes on the same worker. Its single holder
represents one request and one atomic publication. Real hosts also
validate all read dependencies, including holders in other regions.
The structure-free sample checks `Operation::FeaturePlan` and admits
all nine writers of the target without running placement callbacks.
The last line exercises the partial activation planner on a separate
synthetic gravel mark. No server, scheduler or Anvil file is involved.

```text
structures=Disabled block=minecraft:air biome=minecraft:frozen_ocean surface=66 marks=25 first=Some((1, 1208))
structures=Enabled block=minecraft:deepslate biome=minecraft:frozen_ocean surface=66 marks=25 first=Some((1, 1208))
planned=minecraft:gravel delay=2
```

The block sample is local X and Z 8 at absolute Y −9. The first mark
pairs the absolute section Y with a packed local offset. Section Y 1
is array index 5 for a world starting at section −4. For the full
comparison, use the [structure controls](#generating-with-structure-starts).
The example alone cannot establish chunk parity.

### Build as an independent application

The [consumer check](../../test/integration/check_consumer.py) copies the
example into a fresh Cargo workspace and checks the [documented pin](integration-contract.md#installation-and-binding)
against the generated lockfile. It also rejects additional CrabGen packages,
other providers and desktop dependencies. Set `CRABGEN_DATA_263` as above.

```sh
python test/integration/check_consumer.py --fetch --run
python test/integration/check_consumer.py --run
python test/integration/check_consumer.py --local
```

Only the first command allows Cargo to download the pin and dependencies.
The second repeats the check offline. CI uses the third to compile the
current checkout from outside its workspace with no Java data or server.
Append `--run` to exercise local changes with prepared data. The scratch
project and lockfile are temporary. Keep the lockfile of your own application
under version control.

## Available operations

| Release | DataVersion | Queryable graph | Executable through this API |
| --- | --- | --- | --- |
| [26.3](../../versions/java-26-3/src/profile.rs) | 5023 | Fresh generation from empty to full | Normal Overworld quart biomes and carved terrain, with or without structure influences. Starts and references for all 18 sets. Limited activation. |
| [26.4](../../versions/java-26-4/src/profile.rs) | 5136 | Fresh generation including noise biomes | Normal Overworld noise biomes. The standalone generator still uses its [26.4 provider](../../versions/java-26-4/src/lib.rs) directly. |

Both features are enabled by default. An external consumer can pin a
revision and enable only `java-26-3` with `default-features = false`.
For local development beside a checkout named `CrabGen`, use this dependency.

```toml
[dependencies.crabgen-engine]
path = "../CrabGen/crates/crabgen-engine"
default-features = false
features = ["java-26-3"]
```

Use the [compiling example](../../crates/crabgen-engine/src/lib.rs) after
[preparing version data](version-data.md) with reports. Load the verified
cache once at startup. Bind the exact release, signed seed and host world ID
using `World::normal_overworld`. This constructor always assumes a fresh,
normal Overworld with structures disabled. Exclude edited inputs, upgrades,
blending and custom data before using it. A cache for another release,
missing reports or an unknown profile fails before generation.

## Supplying inputs

1. Use `profile(release)` and `Profile::step` for **direct** prerequisites,
   in chunks by Chebyshev distance. The graph describes stock generation
   even when the engine cannot run that step. `Step::inputs` includes the
   center where required. `Step::writes` bounds block writes only.
2. Share the immutable world. Initialize one `World::worker()` per active
   caller and reuse it. The caller can drop a stale result. A call already
   running finishes synchronously.
3. For 26.3 terrain, structure starts out to radius eight and the center's
   references are empty under these settings. Supply nine quart volumes
   from `Worker::biomes` in `ChunkPos::biome_window` order, northwest to
   southeast, X first. The center is index four. `Worker::terrain` rejects
   missing coverage at the world boundary, wrong coordinates and volumes
   issued by any other world instance, even one with the same seed and ID.
   `Worker::fresh_terrain` computes the same dependencies internally for an
   isolated request with no retained neighbors.
4. Recheck holder identity, demand and input revisions in the owning region.
   Apply the result only once. The returned terrain has no decoration,
   lighting, population, activation or storage effects. A host still needs
   to supply these stages before delivery.

## Selecting a biome for a block

For feature filters, use the signed world seed and the same release as
the bound world. Cache the resolver and pass it absolute block coordinates.
Clamp the selected quart Y only when indexing the source volume. The
[26.3 reference](terrain-26.3.md#biome-zoom-reference) includes a near tie
where both the X and Y coordinates change with the distance sum order.

```rust
use crabgen_engine::BiomeZoom;

let at = [172_568, 52, 292];
assert_eq!(BiomeZoom::java_26_3(0).source(at), [43_141, 13, 73]);
assert_eq!(BiomeZoom::new(0).source(at), [43_142, 12, 73]);
```

## Generating with structure starts

For a normal fresh Java 26.3 world with structures enabled, use
[`World::normal_overworld_with_structures`](../../crates/crabgen-engine/src/world/structures.rs).
This binds the same climate graph to the terrain and structure providers.
It enables layout and density contributions. Placing structure blocks and
populating entities still belong to later stages.

1. Use `position.start_window()?` to enumerate the 17 × 17 owner square.
   Call `world.structure_starts(owner)?` on misses. Retain empty results,
   which distinguish completed owners from missing ones. Independent
   workers can query the same immutable world. Cache by binding and
   position, with eviction controlled by the host.
2. Supply all 289 borrowed `StartChunk` values in window order, X fastest,
   to `world.structure_references(position, &owners)?`. The result owns
   packed reference lists and a reusable density sampler. Neighboring
   targets can share 272 of the 289 start results on a one-chunk move.
3. Use `worker.terrain_with_references(position, quarts.each_ref(), &links)?`
   for supplied quart volumes or
   `worker.fresh_terrain_with_references(position, &links)?` for a fresh
   isolated request. Both enforce world identity and position. The
   structure-free methods reject a missing reference stage in this mode.
4. Keep `StartChunk::starts()` for later placement and serialization. A
   successful terrain result alone contains neither structure blocks nor a
   complete chunk record. Recheck the host's live dependencies on commit.

With multiple terrain-adjusting IDs, the default method returns an
ambiguity error. The [observed Java order](selected-structures-26.3.md#mixed-adjustments)
varied between processes. `structure_references_in_order` accepts an
observed traversal and checks for omitted, duplicate and unrelated IDs.
The lexicographic order of the map from `References::entries()` has no
meaning for density calculations. If the capture lists individual starts,
filter it with the bound world's adjusting IDs. Use the same 289 owners
and target for both operations.

```rust
let mut required = world.structure_adjustment_ids(target, &owners)?;
let order: Vec<_> = observed.iter().copied().filter(|id| required.remove(*id)).collect();
let links = world.structure_references_in_order(target, &owners, &order)?;
```

An incomplete observation still fails the final linking step.

For live terrain without a recorded order, call
`structure_references_if_invariant`. For two or three adjusting IDs the
provider checks all two or six permutations, retaining owner order within
each ID. Identical rigid and junction sequences need no resampling. For
different sequences the provider compares every one of the 98,304
normal Overworld density samples by its 32 bits, including signed zero.
One unequal bit or more than three adjusting IDs requires an observed
order. `References::density` exposes the resulting samples inside this
target for verification. This proves only the terrain input. It cannot
infer an order for placing structures or invoking callbacks.

The [structure-enabled player test](rustolia-26.3.md#trial-chamber-request)
exercises this path through placement, packet delivery and restart.

## Fields at the host boundary

- Resolve each block state once by its full namespaced key and all state
  properties, including defaults. Translate each `Biomes::names()` entry
  by key, then use `BiomeId::index` into that table. A local biome ID has
  no numeric relationship to another registry.
- For block Y from −64 through 319 and local X and Z in 0 through 15,
  read blocks, zoomed biomes and flags at `x + 16*z + 256*(y + 64)`.
  Rustolia's carved cells use `(16*z + x)*384 + y + 64`. Store the unzoomed
  quart biomes in 24 sections, Y from −4 through 19. The within-section
  quart index is `x + 4*z + 16*y` with each local axis from 0 through 3.
- Heights are first-free Y. The surface and floor maps before decoration
  also represent the corresponding world-generation maps in these tests.
- [Ordered postprocessing](terrain-updates.md) has 24 lists of packed
  local offsets `x | (y << 4) | (z << 8)`. Retain duplicates. The flags
  are a membership projection. Never install both forms as events.

## Postprocessing before activation

With `java-26-3`, [`activation_263::Rules`](activation-26.3.md#in-memory-rust-plan)
plans a limited subset of postprocessing on a host-supplied decorated
snapshot. Commit the accepted additions and marker consumption together
on the owner. Keep all requests intact if any transition is unsupported.
This is separate from the fresh terrain worker and requires a stable
one-block border around the target. Use `Rules::plan` for queue-only
changes, including [wet lichen](wet-26.3.md) and
[confined lava](supports-26.3.md). [`Rules::transition`](activation-bubble-26.3.md#rust-transition)
also computes interior water-to-bubble replacements on a private copy.
For cross-chunk callbacks, use [`Rules::transition_window`](bubble-edge-26.3.md#engine-contract)
with an explicit visit order and one atomic commit across all destinations.
New integrations use `world.activation_planner()?.transition_window(...)`
as in the [reference consumer](#reference-consumer). This binds the planner
to the world's registry and exposes classified errors.

## Record a host test

For the isolated Rustolia checkout, use the
[offline audit](../../test/integration/host_audit.py) from the CrabGen
root. Set `RUSTOLIA` to the root of the integration checkout. Store
local records with the test logs in an ignored trial directory.

```powershell
$run = New-Item -ItemType Directory test/runs/live263/contract-check
python test/integration/host_audit.py $env:RUSTOLIA > "$run/before.json"
if ($LASTEXITCODE -ne 0) { throw "Unverified Rustolia pin" }
```

Run the [host tests](contract-validation-26.3.md#reproduce-the-qualification).
Repeat the audit with a separate `after.json`. The command requires Git,
Cargo and Python 3.10+. Use `--crabgen PATH` to name a different CrabGen
source checkout. It checks the host manifest and lockfile for the single
direct engine dependency, exact Git revision and 26.3-only provider.
An unsupported dependency layout or mismatched lock fails with a
nonzero exit code and a JSON diagnostic.

A successful check can still report local changes. Retain each branch,
HEAD, relative path list and a description or patch for the local edits.
Check file names before publishing. A source checkout ahead of the engine
pin is common during development. Report the actual locked engine even
if the checker and docs come from a later commit. The audit identifies
source and lock state only. Record build flags, test filters and which
binary ran. Rebuild after changes before claiming clean compatibility.

## Verification

Run the [26.3 capture](reference-26.3.md) for at least `pilot` and
`negative`. Prepare reports for both releases for the mixed-version check.
Prepare a second [reports-free cache](version-data.md) for the admission
test with `python test/vanilla/prepare_data.py --version 26.3 --out test/runs/data-dev/26.3-raw`.
The suite also needs the [structure stage captures](#structure-stage-checks).
From the workspace root in PowerShell, set the paths to those outputs.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_RAW_263 = (Resolve-Path test/runs/data-dev/26.3-raw).Path
$env:CRABGEN_TERRAIN_263 = (Resolve-Path test/runs/live263/terrain).Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures).Path
$env:CRABGEN_MIXED_263 = (Resolve-Path test/runs/live263/mixed-both).Path
cargo test --release --locked -p crabgen-engine --no-default-features --features java-26-4 -- --include-ignored
cargo test --release --locked -p crabgen-engine --no-default-features --features java-26-3 -- --include-ignored
cargo test --release --locked -p crabgen-engine --all-features -- --include-ignored
cargo tree --locked -p crabgen-engine --no-default-features --features java-26-3 --edges normal
```

The [caller tests](../../crates/crabgen-engine/tests/caller.rs) exercise
independent workers, binding and position errors. The [stock replay](../../crates/crabgen-engine/tests/stock.rs)
compares both positions using supplied neighbors. The [graph checks](../../crates/crabgen-engine/tests/stages.rs)
read all generation rows in the 26.3 capture. The 26.3 dependency tree
must exclude the 26.4 provider, Anvil, the application, offline scheduler,
CLI and GUI. The [full squares](terrain-26.3.md) cover the shared worker.
[Live delivery and reload](testing.md#live-generation-in-rustolia) require
separate evidence from the host.

On Windows x86-64 an independent Cargo workspace used just the 26.3 engine
and `serde_json` with Rustolia's `preserve_order` and `arbitrary_precision`
features. With nine caller-supplied volumes, both 98,304-block arrays matched
the stock pilot and negative captures. The results carried 11 and 14 ordered
updates respectively. This also checks that combining JSON features with
the host does not change these two terrain samples.

### Structure stage checks

Prepare the [trial chambers](structures-26.3.md) and
[mixed targets](selected-structures-26.3.md#mixed-adjustments) first.
Set each variable to the directory containing the corresponding capture.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures).Path
$env:CRABGEN_MIXED_263 = (Resolve-Path test/runs/live263/mixed-both).Path
cargo test --locked --release -p crabgen-engine --no-default-features --features java-26-3 --test structures -- --include-ignored --test-threads=1
```

The [engine checks](../../crates/crabgen-engine/tests/structures.rs)
covered two adjacent trial-chamber targets and two mixed targets. Their
884 unique owner coordinates produced nine starts with 1,480 child pieces
and seven links. Two workers per target compared both entry points with
stock at all 393,216 terrain cells, including both biome representations,
heightmaps, flags and ordered updates. All 393,216 structure density
samples matched the stock bits, including 39,062 nonzero values. Both
mixed targets matched in forward and reverse order and passed the
invariance check. A synthetic case with a rounding difference of one
bit correctly failed. The tests reject incomplete windows,
swapped and foreign inputs, omitted reference stages and invalid supplied
traversals. This is an engine test. Rustolia's structure-enabled path
still uses its original provider.

## Ordered feature windows

The [Java 26.3 feature plan](../../crates/crabgen-engine/src/feature_263.rs)
groups the source chunks of a structure-free placement request. It
accepts a caller-supplied order. It does not pick a vanilla traversal,
run the feature code or own a worker pool. See the
[forest control](forest-26.3.md) for a case where reversing that order
changes both the trees and the number of random draws.

1. Call `FeaturePlan::new` once with the ordered sources. Leave ten chunks
   free at each world edge for sources and eleven for a full target. A source reads
   and writes the nine columns in its 3 × 3 window. Every later visit
   sharing a column waits for the earlier batch. Disjoint windows can
   run on the host's existing workers.
2. Call `check_target` for every requested destination. It requires
   all nine direct writers. The caller is responsible for earlier
   placement history and for ordering resources outside the window.
   Shared structure starts require separate coordination.
3. Budget storage using `inputs()`. The current plan holds all unique
   inputs until it succeeds or fails. Include the read border and
   scratch space. Use a single world binding, validate the input
   revisions and keep original generation floors and marks.
4. Call `execute` with a loader and batch callback. Load a private copy
   of each column once. Within a batch, `source()` selects the seed and
   `columns()` borrows nine mutable values, X fastest, center at index
   four. Keep ordered effects with their destination. Complete and join
   all dispatched work before returning from the callback.
5. Return an error to cancel. No columns are returned on failure.
   Side effects outside the private data cannot be rolled back, so
   delay external writes and publication. On success, only finalize a
   covered target after checking every input and the current demand
   again. The output also contains a partially decorated border.

The [external tests](../../crates/crabgen-engine/tests/feature_plan.rs)
exercise concurrent disjoint windows, opposite source orders, negative
coordinates, invalid boundaries, incomplete coverage, failed loaders
and a canceled placement followed by a clean retry.

```sh
cargo test --locked -p crabgen-engine --no-default-features --features java-26-3 --test feature_plan -- --nocapture
```

For a synthetic 32 × 32 destination square in X-fast source order, 34 × 34
sources touched 36 × 36 distinct columns. The plan ran 1,156 visits in
133 batches with at most 12 independent windows in a batch. Replaying
nine sources for each destination separately would require 9,216 visits.
These counts exclude upstream terrain generation and earlier feature
history. Timing, memory use on real terrain and durable continuation at
the border still need separate tests.

## Continuing feature placement across requests

Use [`FeatureStep`](../../crates/crabgen-engine/src/feature_263/history.rs)
with the host's ordered list of sources for the new demand. A column's
`Writers` value records which of its nine neighbors have already visited
it. Bit zero is northwest, four is the column itself and eight is southeast.
A visit sets a bit even if every placement attempt failed.

1. Bind a snapshot to the world, version, seed, generation parameters
   and data fingerprint. Load coverage for every position in the union
   of source windows. Return an error for an unreadable record. A zero
   mask can only represent pristine terrain. The engine rejects disagreement
   among observed receivers of the same source. If all records are missing,
   only the host can distinguish a new world from lost history.
2. Reserve the working set given by `inputs()`. For each position load
   the exact prior value with its frozen floor, pending effects and original
   terrain updates. Each new visit mutates nine private columns. Previously
   completed sources need no working copies.
3. Keep the entire result private. Use `check_target` for requested
   destinations. Preserve incomplete receivers as well as completed
   destinations that have no active ticket. Recheck the full `read_set()`,
   including unchanged receivers, against the same world, input revisions,
   holder identities and demand. Commit masks, values and effects together.
   On cancellation or a lost publication race, discard the candidate and
   replan against the winning snapshot.

Coverage alone cannot restore a tree or an ordered queue. Retain the
partial values or a recoverable representation before eviction or restart.
This library has no save journal. The caller also determines the order
between competing requests. Worker completion order must never select it.

The [independent host test](../../crates/crabgen-engine/tests/feature_history.rs)
moves east across a region boundary. It compares every receiver against
a serial list of source visits and exercises cancellation, a stale reader,
a missing payload, incomplete coverage and retry.

| Synthetic demand | New sources | Private inputs | Pristine inputs |
| --- | ---: | ---: | ---: |
| Initial 5 × 5 targets | 49 | 81 | 81 |
| Move one column east | 7 | 27 | 9 |
| Repeat the second request | 0 | 0 | 0 |

```sh
cargo test --locked -p crabgen-engine --no-default-features --features java-26-3 --test feature_history
```

The [Rustolia single-request control](https://github.com/RustoliaMC/Rustolia/blob/877ba35e978e6330399eb906ac867b8157f3ef89/CRABGEN.md#adjacent-tree-histories)
also checks real placement against one mutable serial grid. See the
[forest example](forest-26.3.md) for the effects of different orders.
The movement counts above measure engine work with a synthetic payload.
Live Rustolia publication and durable storage of this history remain open.

## Recovering an evicted boundary

When an accepted source window is evicted, keep its independent writer
masks and the verified order of the committed prefix. Check the
[recovery preconditions](integration-contract.md#recovering-private-feature-columns)
before using the optional `feature_263` planner. Hosts without that
evidence must retain their private columns.

```rust
use crabgen_engine::{Operation, feature_263::{RecoveryLimits, RecoveryPlan}};

world.capabilities().require(Operation::FeatureRecovery)?;
let limits = RecoveryLimits { max_history: 256, max_sources: 128, max_inputs: 512 };
let plan = RecoveryPlan::new(&history, &missing, limits, read_committed_mask)?;
let recovered = plan.execute(load_pristine, place_privately)?;
// Revalidate the generation binding, history revision and plan.read_set().
// Replace only the requested private values in one host transaction.
```

The host functions above have the same roles as in the
[executable test](../../crates/crabgen-engine/tests/feature_recovery.rs).
It uses a synthetic column whose eastern writes depend on its western
input and preserves duplicate marks. A live implementation must retain
all placement inputs and effects. The caller chooses appropriate budgets.

After [verifying both forest recordings](feature-order-26.3.md#reproduce),
run the engine test from the repository root.

```powershell
$env:CRABGEN_ORDER_263 = (Resolve-Path test/runs/live263/forest-order/evidence).Path
cargo test --locked -p crabgen-engine --no-default-features --features java-26-3 --test feature_recovery -- --include-ignored --nocapture
```

The seed-zero recordings each contain 49 visits affecting 81 private
columns. For a shift east, 18 existing columns have to be available
alongside nine new columns. The first recording needed 46 earlier visits
and 78 inputs to restore the boundary. The second needed 38 visits and
68 inputs. After seven new visits, all 27 affected values matched
uninterrupted execution. A second eviction recovered all 90 positions.
The counts come from the recorded stock orders. The effect comparison
here exercises the synthetic host, separately from vanilla block parity.
