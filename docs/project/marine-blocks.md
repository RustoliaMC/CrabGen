# Shipwreck and ocean ruin placement in Java Edition 26.4

[MarineBlocks](../../versions/java-26-4/src/marine_blocks.rs) places stock `minecraft:shipwreck`, `minecraft:shipwreck_beached`, `minecraft:ocean_ruin_cold` and `minecraft:ocean_ruin_warm` starts from [piece generation](pieces.md) through the [template engine](template-blocks.md).

## Scheduling

Build `MarineBlocks::overworld(data, registry, seed)` once per world. Keep mutable `marine_blocks::Progress` with the owners of the starts. For each target chunk, call `place_with(world, target, start, progress, random, sink)` in reference order, continuing the counted decoration stream across starts of the same structure slot. Apply effects immediately when a later write or marker could change the result. The `place` convenience method buffers effects. Save the owner's updated start via `progress.apply(start)` after all its targets have run.

For these stock templates the smallest square neighborhood is **3×3 centered on the target**. Both requested height layers are frozen first-free generation heights. The actual block reads and writes must include changes by earlier pieces and targets.

- Shipwrecks use `OceanFloorWg`. Their first intersecting target averages the heights in the **unrotated** footprint, truncating toward zero. Beached hulls use the minimum `WorldSurfaceWg` height minus half the template height and a draw from 0 through 2. Both retain the adjusted position, bounding box and `height_adjusted` flag. The unrotated 9 by at most 28 footprint lies in the owner and its southern neighbor. After rotating about (4, 0, 15) the intersected chunks are within one chunk east or west and in those same two rows.
- Each intersecting ocean ruin piece starts from `OceanFloorWg` at its origin on every target. Across its rotated footprint it descends through live air, water and ice-tagged blocks. If the deepest drop exceeds two blocks and enough columns are deep, it shifts to one above the minimum. The resulting bounding box and template Y are saved. Each piece fits within 16 by 16 horizontally, even for multi-piece clusters. Shape reconciliation near the target edge can read or write the adjoining chunk.

## Processors and effects

Ruin decay uses a position-seeded legacy float at each transformed block. Air and structure markers are excluded from placement. Archaeology shuffles the surviving **whole piece** before clipping, with a positional random source at the adjusted origin derived from the level seed. The cap is five matching blocks per piece. Cold ruins replace gravel with suspicious gravel. Warm ruins replace sand with suspicious sand, leaving any gravel alone. Both receive a position-derived loot seed and the corresponding cold or warm archaeology table. Only cold ruins have multiple material overlays. Their order affects decay, subsequent floor scans and surviving block entities.

The sink handles `BlockEntity` payloads, `Changed`, `Neighbors`, and explicit fluid and block tick requests. Marker `Loot` effects assign a table and seed to the chest at the indicated position. Ship markers use the chest below the marker. Ruin markers place a chest with the appropriate waterlogged state. A `Drowned` effect requests a persistent drowned at X and Z plus 0.5, with Y unchanged. The marker becomes water at Y 63 or below and air above. Retain repeated requests and process removals when a block is overwritten.

Entity equipment, passengers, simulation, tick deduplication, final save serialization and interactions with untested surrounding blocks remain outside this comparison.

## Stock replay

Run with a local Java 26.4 server JAR, JDK and prepared data cache. The standalone Java probe initializes a game test level without entering the server tick loop. The extracted files and fixture stay local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MarineBlockVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/marine-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) MarineBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Marine block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MARINE_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib marine_blocks:: -- --include-ignored
```

The [probe](../../test/vanilla/MarineBlockVectors.java) calls stock `StructureStart.placeInChunk` on a controlled level, retaining changes across targets for each start. The Rust replay regenerates each start, supplies the captured initial blocks and frozen heights, and checks the ordered trace, surviving loot tables and seeds, complete saved start compound, draw count and next long after each target. Java flags are recorded for diagnosis and excluded from comparison because `OreWorld` accepts a state and position.

- Six natural starts use terrain generated with carving. Seed 12345 has a submerged ship at (−1328108, 725630) and cold ruins at (1021, 1020) and (1026, 1006). Seed 0 has a beached ship at (14, 8), a single warm ruin at (−797358, 645129) and a seven-piece warm ruin cluster at (−142893, −646675). The game test level supplies its own seed of 0 to the capped archaeology processor even on the seed 12345 rows. The replay uses that recorded seed for the processor and the row seed for starts and decoration. A real world uses one seed throughout.
- Forced seed 0 starts on stepped terrain add 20 submerged hulls, 11 beached hulls, 12 cold ruin starts and 12 warm starts covering every warm template.
- The 61 starts span 270 target calls with 44,590 writes, 7,329 height lookups, 94,728 water tick requests, 76,252 block tick requests, 32,087 neighbor notifications, 2,318 block entity accesses and 146 drowned requests. The replay checks the surviving table names and seeds after the [template block entity conversion](template-entities.md). Every Rust block and height access stays in the target's 3×3 neighborhood.
