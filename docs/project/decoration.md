# Overworld decoration order in Java Edition 26.4

The [decoration scheduler](../../versions/java-26-4/src/decoration.rs)
prepares structure and feature calls with the same slot indices and random
seeds as the stock game. It does not place blocks. Structure intersections,
feature placement modifiers, biome filters and writes to neighboring chunks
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
   signed seed. `entry.random()` creates the counted xoroshiro stream at
   its first draw. Retain that stream throughout a single slot.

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

## Reproduce the comparison

Follow the [cache setup with reports](version-data.md#prepare-a-cache)
and the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep the PowerShell 7 session with `$run`, `$cp` and JDK 25. From the
repository root run

```powershell
$probe = (Resolve-Path test/vanilla/DecorationVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe decoration.txt
    if ($LASTEXITCODE -ne 0) { throw 'Decoration probe failed' }
    $hash = (Get-FileHash -LiteralPath decoration.txt -Algorithm SHA256).Hash
    if ($hash -ne '478a388145a66c4c222a144707c9dde9a3339235e1a1db5bb5d2b35fb527ef4e') {
        throw "Unexpected decoration transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_DECORATION = Join-Path $run.FullName decoration.txt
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
