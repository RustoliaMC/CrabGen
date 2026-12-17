# Ore placement in Java Edition 26.4

[Ores](../../versions/java-26-4/src/ores.rs) executes configured
`minecraft:ore` and `minecraft:scattered_ore` features on a mutable
block neighborhood. These are decoration calls. The earlier terrain
pass handles the [large ore veins](veins.md) in the noise fill.

The stock registry has 35 named configured ore features. The normal Overworld
uses 27 of them through 35 placed IDs. Eight others, including the two
scattered ancient debris definitions, were tested separately on synthetic
materials with Overworld height limits. This provides no evidence about
other dimensions' biome schedules or terrain.

For ice-cave sequences, also call `ores.with_branches(&blocks, &graph)`
to bind 26 inline definitions from the [dispatch graph](branches.md).
The first vein can restore stone or deepslate using an either-tag test
inside a height check. Run the second vein only if the first succeeds.
See the combined [lake and ore trial](neighborhood.md).

## Integrating with the decoration pass

1. Load a verified [cache with reports](version-data.md#prepare-a-cache)
   and its `BlockRegistry`. Build `Ores::load(&data, &blocks)` and
   `Modifiers::with_blocks(&data, &blocks)` once per cache.
2. Supply a mutable `OreWorld` implementing the [modifier reads](decoration.md)
   and `set_block(at, state)`. Use absolute block coordinates and the same
   state IDs as the registry. Return first available Y for
   `HeightSource::OceanFloorWg`. Every read must observe previous writes.
3. Get the configured ID via `modifiers.configured_id(entry.id)`. A placed
   ID need not equal its configured ID. For example, both
   `minecraft:ore_iron_upper` and `minecraft:ore_iron_middle` call
   `minecraft:ore_iron`. Check `ores.supports(configured_id)` to dispatch.
4. Run the entry with the existing chunk stream. The callback in the
   [Rust example](../../versions/java-26-4/src/ores.rs) calls
   `ores.place(world, id, at, random)`. A feature consumes draws between
   attempts in the same placement chain.

The largest accepted size is 64. Its horizontal footprint spans 26
blocks per axis. Reserve a 3 × 3 chunk neighborhood for the Overworld
chains, including adjacent air reads. A write error stops traversal
and leaves prior changes in the caller's buffer. Discard or roll back
that buffer on failure. Overlapping neighborhoods require ordered writes.

## Geometry and order

Each [ordinary vein](../../versions/java-26-4/src/ores/vein.rs) starts
with an angle and two Y draws. The first height test scans the horizontal
footprint for at least one ocean-floor height reaching the minimum Y of
the vein's bounds. If none qualifies, the feature returns false without
drawing sphere radii.

The endpoints use double sine and cosine of a single-precision angle.
The radius curve uses the game's quantized sine shared with
[carvers](../../crates/crabgen-worldgen/src/carvers/geometry.rs). After
rejecting contained spheres, 26.4 accumulates one inclusive Y interval
per X, Z column. It visits columns in ascending X, then Z, then ascending
Y inside each column, clipped to −64 through 319.

[Replacement targets](../../versions/java-26-4/src/ores/config.rs) use
the first matching tag, block and height tests in data order. Tuff can
select different output states above and below Y 4. For partial exposure
probabilities, a matched target consumes a float before checking its
six neighbors. Probabilities of zero and one consume no such draw.
An ordinary ore returns true if it wrote any block.

Scattered placement draws the number of attempts inclusively from zero
to the configured size. Each offset uses the difference of two floats
on each axis, rounded with Java's tie rule. The return value is true
even with zero writes.

## Reproduce the stock comparison

Use PowerShell 7, the [cache setup](version-data.md#prepare-a-cache)
and the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep the session with `$run`, `$cp` and JDK 25. Run the following from
the repository root using fresh output names in the ignored run folder.

```powershell
$probe = (Resolve-Path test/vanilla/OreVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe ores.txt
    if ($LASTEXITCODE -ne 0) { throw "Direct ore probe failed" }
    $hash = (Get-FileHash -LiteralPath ores.txt -Algorithm SHA256).Hash
    if ($hash -ne '07302acdc6fd6686c2108bfabef6cf9c94de79a73d4e607938207a0ac4c5220f') {
        throw "Unexpected ore transcript $hash"
    }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe chains.txt --chains
    if ($LASTEXITCODE -ne 0) { throw "Ore chain probe failed" }
    $hash = (Get-FileHash -LiteralPath chains.txt -Algorithm SHA256).Hash
    if ($hash -ne '986e7c9a44daea440965f41834f47b24fe43b65459b59ae25062e11830cab6b0') {
        throw "Unexpected ore chain transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_ORES = Join-Path $run.FullName ores.txt
$env:CRABGEN_ORE_CHAINS = Join-Path $run.FullName chains.txt
cargo test --locked --release -p crabgen-java-26-4 --lib ores:: -- --include-ignored
```

[OreVectors.java](../../test/vanilla/OreVectors.java) runs stock features
from the dynamic registry. It records the ordinary vein's direct section
writes through a test `LevelChunkSection` and the scattered feature's
world-level writes. Both paths use the same mutable overlay. No gameplay
ticks or server processes participate.

The [Rust replay](../../versions/java-26-4/src/ores/tests.rs) matched
each ordered position and state ID, success flag, draw count and next
signed long in both transcripts on Windows x86-64 with OpenJDK 25.0.1.

| Trial | Calls | True results | Ordered writes |
| --- | ---: | ---: | ---: |
| Direct configured features | 3,430 | 1,467 | 192,919 |
| Overworld modifier chains | 280 | 205 | 55,853 |

Direct trials reset the overlay each time. Each of the 35 IDs receives
seven profiles and 14 heights from −144 through 480. Profiles cover
stone, deepslate, tuff, packed ice, netherrack, mixed ground and empty
columns. Each `attempt` row records the ID, profile, seed and X, Y, Z.

The `--chains` mode uses the eight seed and chunk pairs in the
[decoration comparison](decoration.md#measured-coverage). It selects all
35 Overworld ore slots from the full ordering and invokes vanilla
`FeaturePlacer.placeWithBiomeCheck`. The controlled biome alternates
between a member of the slot and the void biome. The mixed ground
overlay persists across all slots in a chunk. Of the writes, 14,274
crossed a chunk boundary and 4,206 revisited a position written earlier
in the same trial. A `chunk` row gives seed and chunk X, Z. Each `slot`
row names the placed ID and member biome.

Both modes record `write` rows with X, Y, Z and numeric state ID, then
an `end` row with the result, draw count and next long. These controlled
checks isolate ores. Full decoration with natural terrain and competing
features remains a separate integration test.
