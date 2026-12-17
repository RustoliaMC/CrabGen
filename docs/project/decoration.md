# Overworld decoration order in Java Edition 26.4

The [decoration scheduler](../../versions/java-26-4/src/decoration.rs)
prepares structure and feature calls with the same slot indices and random
seeds as the stock game. The [modifier interpreter](../../versions/java-26-4/src/decoration/modifiers.rs)
can produce candidate positions for all 197 top-level placed features.
Structure intersections, configured feature algorithms and block writes
remain separate stages.

## Using the scheduler

Build `Decoration::overworld(&data)` once from the pinned [generation
cache](version-data.md). The table can be shared across worlds and
workers. A chunk plan borrows the table and allocates no new containers.

1. Collect the namespaced IDs in the union of the **block biome** palettes
   from the center chunk and its eight neighbors. If building the palettes
   from scratch, the [biome zoom](density-26.4.md) also needs adjacent
   quart samples, for a 5 × 5 source neighborhood.
2. Call `decoration.plan(seed, [cx, cz], names, structures)` with absolute
   chunk coordinates, the biome names and the structure generation switch.
   Duplicate names and their order have no effect. Known non-Overworld
   biomes are ignored. An unregistered biome is an error.
3. Read `plan.decoration_seed` and iterate `plan.entries()` in order.
   Each entry gives the kind, step ordinal, index, namespaced ID and
   signed seed. Use `entry.random()` for isolated first-draw checks.
   During actual traversal retain a single counted xoroshiro wrapper
   across the chunk so its remaining Gaussian sample survives reseeding.

The full table for the normal Overworld is

| Step | Name | Structure slots | Placed features |
| ---: | --- | ---: | ---: |
| 0 | raw_generation | 0 | 0 |
| 1 | lakes | 0 | 4 |
| 2 | local_modifications | 0 | 6 |
| 3 | underground_structures | 5 | 4 |
| 4 | surface_structures | 44 | 4 |
| 5 | strongholds | 0 | 0 |
| 6 | underground_ores | 0 | 55 |
| 7 | underground_decoration | 3 | 11 |
| 8 | fluid_springs | 0 | 3 |
| 9 | vegetal_decoration | 0 | 109 |
| 10 | top_layer_modification | 0 | 1 |

## How ordering affects the seed

The [table builder](../../versions/java-26-4/src/decoration/order.rs)
processes all 57 possible biomes. In the pinned data the order of the
`minecraft:is_overworld` tag matches the first occurrence of each biome
in the Overworld climate table. Each feature is ranked on first encounter.
Each biome adds an ordering constraint between consecutive features,
including across steps. A depth-first traversal visits roots and outgoing
edges by step and encounter rank. Reversing completion order gives the
feature table. Contradictory constraints cause a cycle error.

Each step visits structures first when enabled. All 52 structure registry
entries occupy slots across the steps, including entries without starts
in the Overworld. Then the game runs each selected placed feature once,
using its index in that step's full table. For example, a sole selected
feature at index 14 keeps index 14. Disabling structures preserves all
feature indices. A structure and feature can therefore share a slot seed.

The decoration seed uses the minimum block X and Z of the target chunk.
The individual seed adds the index and 10,000 times the step ordinal to
the decoration seed, wrapping as a signed 64-bit Java long.

## Traversing placement modifiers

Build `Modifiers::with_blocks(&data, &blocks)` once using the cache and
its `BlockRegistry`. Select slots through `modifiers.schedule().plan(...)`.
The catalog evaluates all 13 modifier types used by the 197 top-level
Overworld features. The lightweight `Modifiers::overworld(&data)`
constructor only needs embedded data and keeps the original 105-chain
subset for report-free checks. Look up an ID with `modifiers.supports(id)`.
Calling `visit` for an unsupported chain fails before any draws or callbacks.

| Modifier | Required data or behavior |
| --- | --- |
| `count` | A fixed count, inclusive uniform, clamped uniform or two weighted constants |
| `in_square` | Draw X and then Z in 0 through 15 relative to the current position |
| `height_range` | Uniform, trapezoid or very biased toward the bottom, using the normal Overworld anchors |
| `offset` | Integer constants, symmetric trapezoids or clamped normals drawn in X, Y, Z order |
| `rarity_filter` | A single float draw compared to the reciprocal chance |
| `biome` | The block biome at the current position must contain this placed feature |
| `heightmap` | First available Y, rejecting empty columns at −64 |
| `surface_relative_threshold_filter` | Inclusive Y bounds relative to the requested height |
| `surface_water_depth_filter` | Difference of live world surface and ocean floor |
| `noise_based_count` | Ceiling of the offset and scaled biome noise |
| `noise_threshold_count` | Switch count at the specified biome noise threshold |
| `block_predicate_filter` | Query block, fluid, support and survival properties at the current position and its neighbors |
| `environment_scan` | Check the start, then search vertically up to the configured distance |

This scope covers only the pinned Overworld's top-level chains. A nested
placed feature inside a tree or patch may use additional providers.
The two noise counts use the fixed legacy seed 2345 field shared with
biome temperature. The sample rounds to float, then widens to double for
the threshold or scaled ceiling. An environment scan first requires a
valid starting block. It tests the final position even if the search
leaves the allowed material, which permits a scan through air to land
on a solid surface. Moving beyond the build height ends the scan.

For each supported slot, call `modifiers.visit(entry, [cx, cz], &mut random,
&mut context, callback)`. It reseeds the shared `WorldgenRandom<Xoroshiro>`
at the start of the slot. Traversal starts at `[16 * cx, -64, 16 * cz]`
and follows the data order depth first. The callback receives the mutable
context, configured feature ID, absolute position and mutable stream. Its
draws and mutations affect the next attempt. The result is true if any
callback returned true. All attempts still run unless an error propagates.

Implement `PlacementContext` with block-biome, first-available height and
live state ID queries. Return the registry's void air ID outside the build
height, matching a stock protochunk. Preserve the distinction between
generation and live heightmaps.
Positions may exceed the build height or cross a chunk edge. Supply the
surrounding columns and biome views needed by the chain. For example,
`pointed_dripstone` can offset X and Z by ten blocks after `in_square`.
A missing read is an error. Do not parallelize overlapping callbacks
or precompute their positions in isolation.

The Gaussian provider narrows the double to a float before scaling.
The [precision measurements](../../crates/crabgen-worldgen/README.md#gaussian-pairs-and-reseeding)
show a raw double divergence. All compared clamped positions agreed.

## Reproduce the comparison

Follow the [cache setup with reports](version-data.md#prepare-a-cache)
and the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep the PowerShell 7 session with `$run`, `$cp` and JDK 25. From the
repository root run

```powershell
$probe = (Resolve-Path test/vanilla/DecorationVectors.java).Path
$modifiers = (Resolve-Path test/vanilla/ModifierVectors.java).Path
$predicates = (Resolve-Path test/vanilla/PredicateVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe decoration.txt
    if ($LASTEXITCODE -ne 0) { throw 'Decoration probe failed' }
    $hash = (Get-FileHash -LiteralPath decoration.txt -Algorithm SHA256).Hash
    if ($hash -ne '478a388145a66c4c222a144707c9dde9a3339235e1a1db5bb5d2b35fb527ef4e') {
        throw "Unexpected decoration transcript $hash"
    }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $modifiers modifiers.txt
    if ($LASTEXITCODE -ne 0) { throw 'Modifier probe failed' }
    $hash = (Get-FileHash -LiteralPath modifiers.txt -Algorithm SHA256).Hash
    if ($hash -ne '6290f1154d22c8e9ad7a3e0f5860df88c57eb2db9c9e6175c498717d1f1da217') {
        throw "Unexpected modifier transcript $hash"
    }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $modifiers all.txt --all
    if ($LASTEXITCODE -ne 0) { throw 'Full modifier probe failed' }
    $hash = (Get-FileHash -LiteralPath all.txt -Algorithm SHA256).Hash
    if ($hash -ne '8c8dfecbf645f48c689ec47a3f8326c1f07a86ab416dbb05fee439faac37c854') {
        throw "Unexpected full modifier transcript $hash"
    }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $predicates predicates.txt
    if ($LASTEXITCODE -ne 0) { throw 'Block predicate probe failed' }
    $hash = (Get-FileHash -LiteralPath predicates.txt -Algorithm SHA256).Hash
    if ($hash -ne '5c91339729e69e2d7ccc584b4fde977805aa29ce3803e2859ca78f2d7852afea') {
        throw "Unexpected block predicates $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_DECORATION = Join-Path $run.FullName decoration.txt
$env:CRABGEN_MODIFIERS = Join-Path $run.FullName modifiers.txt
$env:CRABGEN_ALL_MODIFIERS = Join-Path $run.FullName all.txt
$env:CRABGEN_PREDICATES = Join-Path $run.FullName predicates.txt
cargo test --locked --release -p crabgen-java-26-4 --lib decoration:: -- --include-ignored
```

[DecorationVectors.java](../../test/vanilla/DecorationVectors.java) loads
the stock dynamic registries and calls `FeatureSorter.buildFeaturesPerStep`.
The helper selects indices using the game's step mappings and groups
structures by registry step. It records actual `setSeed` calls on a
tracing xoroshiro stream wrapped by the stock `WorldgenRandom`. This
isolates scheduling without invoking any placement code.

The output must be a new file under `test/runs`. Each `chunk` row gives
the world seed, chunk X and Z, structures flag, decoration seed and biome
names. Each subsequent `structure` or `feature` row gives the step, index,
ID, assigned seed and first signed long from that stream. Lines are UTF-8
with LF separators.

## Measured coverage

The [Rust comparison](../../versions/java-26-4/src/decoration/tests.rs)
matched all 74 schedules on Windows x86-64 with OpenJDK 25.0.1, including
3,806 placed feature entries and 468 structure slots. It checked order,
IDs, index, assigned seed and first random long. Cases include the entire
table, each of the 57 individual biomes and eight actual neighborhoods
with structures enabled and disabled. The actual neighborhoods use the
following world seeds and center chunk coordinates.

| Seed | Center chunks |
| ---: | --- |
| 12345 | (1008, 1008), (1039, 1039), (4449, 7185) |
| 0 | (0, 0) |
| −1 | (−1, 0) |
| 42 | (1, −1) |
| −9223372036854775808 | (17, −17) |
| 9223372036854775807 | (1874997, −1874998) |

The separate neighborhood replay rebuilt all nine block-biome palettes
per case in Rust and matched the eight unions recorded by Java. Only
that replay needs the optional climate report. The order and seed replay
also runs with the embedded-data-only cache.

### Modifier replay

[ModifierVectors.java](../../test/vanilla/ModifierVectors.java) sends the
original modifier lists to the stock `FeaturePlacer.placeWithBiomeCheck`.
It uses controlled column heights and switches between a biome containing
the recording feature and the void biome. The recording feature logs an
absolute position and consumes one signed integer per call. This isolates
the modifier order from the behavior of actual block placements. No
server, gameplay ticks or world writes are involved.

The [Rust replay](../../versions/java-26-4/src/decoration/modifiers/tests.rs)
matched both probe modes, checking each configured feature ID, position,
interleaved random integer, success flag, draw count and next long.

| Controlled view | Chains | Additional cases | Slots | Callback positions |
| --- | ---: | ---: | ---: | ---: |
| Height and biome queries | 105 | 11 | 851 | 23,155 |
| `--all` with block and fluid queries | 197 | 35 | 1,611 | 41,215 |

The eight coordinates above each run a complete pass in stock order.
The additional individual cases at chunk (0, 0) cover chains with no
callback in those eight runs. The helper selects each such seed by
ascending search from zero. Every supported chain produced at least one
recorded position. The full probe uses synthetic strips of ground,
pools and underground layers. The evidence applies to these controlled
reads and callback draws only.

[PredicateVectors.java](../../test/vanilla/PredicateVectors.java) checks
the [compiled state flags](../../versions/java-26-4/src/decoration/modifiers/states.rs)
against every one of the 37,840 registered block states. Each row gives
the numeric state ID and a bit mask. From the low bit, the nine flags
represent legacy solidity, replaceability, sturdy top and bottom faces,
liquid block, empty fluid, water, source water and lava. All rows matched
in the empty block view. This checks placement support for fresh terrain,
without runtime block entities or gameplay interactions.
