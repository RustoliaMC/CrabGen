# Java 26.4 Nether biome features

[`nether_features::Features`](../../versions/java-26-4/src/nether_features.rs)
runs all 37 placed features from the five stock Nether biomes. Supply a
prepared data cache and a seeded [Nether terrain source](nether.md).
The feature pass works on carved chunks before lighting or simulation.

## Running a neighborhood

1. Construct `Features::new(&data, &terrain)` once per world. Generate each
   terrain chunk and give ownership to `features.prepare(chunk)`. Keep the
   resulting `DecorationChunk` through the last center that can write to it.
2. Put the chunks in rows with X increasing fastest. Include a one-chunk
   ring around the centers that will run. To receive all neighboring writes
   for a requested square, run centers one chunk beyond the square and
   prepare terrain one more chunk beyond that.
3. Call `features.decorate_rows(&mut chunks, width)` with the full width,
   including the ring. Alternatively, call `features.decorate_row(rows)`
   on three complete rows at a time in increasing Z order. The middle
   row supplies the centers. Reuse the overlapping rows and their writes.
   Serialize overlapping windows. Independent terrain can be prepared by
   the shared worker pool.
4. Read `terrain()` for the block and biome volumes, `live()` for the four
   final heightmaps and `map(source)` for any individual map. Preserve
   `post_processing()` order and duplicate positions within each section.
   `fluid_ticks()` retains the first request per fluid and location with
   zero protochunk delay. No clock advances during generation.

The `decorate_rows_with` and `decorate_row_with` variants accept a structure
callback for every structure slot in the vanilla schedule. Its arguments
are a mutable `Window`, the center chunk, the [slot](decoration.md) and its
seeded random stream. Return `Ok(None)` to omit the slot from the trace,
or `Ok(Some(success))` to retain its result and draw count. The callback
error type must implement `From<nether_features::Error>`. On failure
discard the affected neighborhood, since preceding writes are visible.

`Window` implements `OreWorld` and offers `mark`, `schedule_lava`,
`block_entity` and `set_block_entity`. Replacing a block type removes any
old entity. Structure callbacks own payload normalization and persistent
progress across center chunks. The structure-free comparison below
does not verify those callbacks against generated structures.

## Why order matters

The Nether and Overworld share feature precedence sorting. Each dimension
has its own ordered biome table and vertical anchors. The scheduler
selects features from all nine block-biome palettes without renumbering
indices. A single counted random stream follows the vanilla step and
feature seeds.

The Nether floor scan starts at the live motion-blocking height.
It excludes bedrock, counts air and fluids as open, and collects the
entire layer modifier output before subsequent filters and placements.
Changing the world while collecting those positions can shift later
features. The two generation heightmaps remain frozen while all four
live maps track writes.

The terminal handlers cover lava springs, ores, gravel, ancient debris,
glowstone, fire, fungi, vines, mushrooms, basalt, blackstone and delta
formations. A direct ore-section write bypasses generic region
post-processing. In particular, magma and soul sand ores do not mark
every position above them. A delta placing magma through the region
writer does mark the position above.

## Stock comparison

The [probe](../../test/vanilla/NetherFeatureVectors.java) uses unmodified
26.4 classes and a temporary game-test server. It supplies a normal
world preset so basalt placement sees the true Nether generator for
sea-level and height anchors. It then runs the stock feature placer
over separate in-memory chunks with no structures, entity population,
ticks, existing saves or lighting. Run from the repository root with
the same [cache and JDK](nether.md) used for terrain checks.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/NetherFeatureVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/nether-features-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherFeatureVectors features.bin
    if ($LASTEXITCODE -ne 0) { throw "Nether probe failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherFeatureVectors orders.bin --orders
    if ($LASTEXITCODE -ne 0) { throw "Nether order probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NETHER_FEATURES = Join-Path $run.FullName features.bin
$env:CRABGEN_NETHER_ORDERS = Join-Path $run.FullName orders.bin
cargo test --locked --release -p crabgen-java-26-4 --lib -j 2 -- nether_features:: --include-ignored --test-threads=2
```

Ten five-by-five center squares and six additional single centers cover
seeds 0 and 12345. The extra centers exercise rare mushroom attempts
above the Nether roof. Each test starts with a fresh halo and keeps
earlier writes in order. The 256 centers cover all 37 placed roots.
Thirty-four roots recorded at least one success. The shared Overworld
spring and both heightmap mushroom placements recorded no successes.
The mushroom checks include five draws that passed their rarity filter.

| Compared field | Count | Differences |
| --- | ---: | ---: |
| Raw structure-query column cells | 32,768 | 0 |
| Feature step, index, result and draw count | 5,759 | 0 |
| Final block states including neighboring chunks | 35,651,584 | 0 |
| Six heightmaps per chunk | 835,584 | 0 |
| Ordered post-processing marks | 2,537 | 0 |
| Ordered pending lava ticks | 1,865 | 0 |

The replay recorded 2,620 successful slots and 2,132,929 counted draws.
Columns come from the separate stock `getBaseColumn` query, using
netherrack for Java's solid sentinel. No structure blocks, light values
or populated entities contribute to these comparisons.

## Neighbor order and overlap

The separate `--orders` fixture exercises two seed 12345 squares of
8 by 8 requested chunks. The bastion area spans X −100 through −93
and Z 2 through 9. The origin area spans −4 through 3 on both axes.
These are the [multi-dimension trial](creation.md#multi-dimension-trials)
locations. The controlled replay omits structures, allowing overlap
between biome features to be measured independently.

Each JVM case records the order of centers, the per-slot results and
the same final fields as the main test. The [Rust replay](../../versions/java-26-4/src/nether_features/tests/orders.rs)
uses a fresh terrain halo and retains earlier writes as each center
visits its nine chunks. All 776 center traces and 1,072 complete chunks
matched the JVM across six cases, including 70,254,592 block states.
The table counts differences between JVM schedules within the requested
8 by 8 square only.

| Area | First order | Second order | Changed cells |
| --- | --- | --- | ---: |
| Bastion | 12 by 12, X fastest | Same centers, reversed | 435 |
| Origin | 12 by 12, X fastest | Same centers, reversed | 7,290 |
| Origin | 12 by 12, X fastest | 10 by 10, X fastest | 575 |
| Origin | 12 by 12, X fastest | 10 by 10, Z fastest | 595 |
| Origin | 10 by 10, X fastest | 10 by 10, Z fastest | 20 |

At the 47 different bastion positions in the initial live trial, the
current row order reproduced the CrabGen block and the reversed order
reproduced the stock block. Three pairs of centers account for 44 of
these positions. Both ore features require netherrack, so the first
successful replacement wins.

| Earlier feature in row order | Earlier feature in reversed order | Overlapping cells |
| --- | --- | ---: |
| Blackstone at (−93, 4) | Magma at (−94, 5) | 38 |
| Magma at (−95, 4) | Blackstone at (−96, 5) | 3 |
| Blackstone at (−93, 1) | Magma at (−93, 2) | 3 |

The other three positions involve enclosed lava springs. At the origin
the 575 differences from removing one ring of centers correspond to
the crimson vegetation differences. At the remaining five positions,
changing to Z-first traversal reproduces the other observed ore states.
These are diagnostic comparisons. Reversing traversal also introduces
other disagreements. Production retains a single deterministic order.

## Replay a native feature sequence

Use the [flight recording instructions](chunk-dependencies.md#record-forced-loads)
for both areas. Keep `$run` and `$cp` from the feature probe and use
the full paths to the two server recordings. The optional inputs append
two cases to the fixed controls.

```powershell
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherFeatureVectors trace.bin --orders $bastion $origin
    if ($LASTEXITCODE -ne 0) { throw "Trace replay failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_NETHER_ORDERS = Join-Path $run.FullName trace.bin
cargo test --locked --release -p crabgen-java-26-4 --lib -j 2 -- nether_features::tests::orders --include-ignored --nocapture
```

Each recording had 196 distinct Nether feature centers. The test uses
the event start times to order them. This is evidence for these runs
with one generation worker. Concurrent starts alone would not recover
the order of arbitrary interleaved writes.

In two fresh frozen runs on Windows x86-64, the stock saves differed
from the earlier stock saves at 5 bastion and 538 origin positions.
Compared with the original Rust worlds, they differed at 42 and 53
positions. The stock replay using each recorded order reproduced all
95 stock values there. Across the two structure-free replays the
recorded orders changed 60 and 53 cells from the standard row sweep.
The bastion itself covered 18 of the 60 changes in the live save.
