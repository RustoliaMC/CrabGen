# Calling the generation engine

[`crabgen-engine`](../../crates/crabgen-engine/src/lib.rs) is a synchronous
Rust library. A host owns the world, pool, request queue, neighbor lifetimes,
cancellation and installation. No stage opens a save, starts a thread, waits
for another ticket or runs game ticks.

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
meaning for density calculations.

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

## Verification

Run the [26.3 capture](reference-26.3.md) for at least `pilot` and
`negative`. Prepare reports for both releases for the mixed-version check.
From the workspace root in PowerShell, set the paths to those outputs.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_TERRAIN_263 = (Resolve-Path test/runs/live263/terrain).Path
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
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures-repeat).Path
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
