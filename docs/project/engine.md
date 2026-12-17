# Calling the generation engine

[`crabgen-engine`](../../crates/crabgen-engine/src/lib.rs) is a synchronous
Rust library. A host owns the world, pool, request queue, neighbor lifetimes,
cancellation and installation. No stage opens a save, starts a thread, waits
for another ticket or runs game ticks.

## Available operations

| Release | DataVersion | Queryable graph | Executable through this API |
| --- | --- | --- | --- |
| [26.3](../../versions/java-26-3/src/profile.rs) | 5023 | Fresh generation from empty to full | Normal Overworld quart biomes and carved terrain without structures |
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
changes. [`Rules::transition`](activation-bubble-26.3.md#rust-transition)
also computes interior water-to-bubble replacements on a private copy.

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
