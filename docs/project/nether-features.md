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
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherFeatureVectors features.bin
    if ($LASTEXITCODE -ne 0) { throw "Nether probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NETHER_FEATURES = Join-Path $run.FullName features.bin
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- nether_features:: --include-ignored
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
