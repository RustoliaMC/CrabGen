# Java Edition 26.4 mineshaft placement

[Start generation](mineshafts.md) supplies a `Generated` structure with ordered child pieces. The `mineshaft_blocks` module places normal and mesa mineshafts into one target chunk at a time, using the current blocks through `OreWorld`.

## Calling the placer

1. Build `MineshaftBlocks::overworld(data, blocks)` once for a pinned registry. Keep a separate `Progress::default()` for each world.
2. At the target chunk's matching structure decoration entry, obtain the counted stream with `entry.random()`. Pass the **same mutable stream** to each linked start for that entry in reference order.
3. Call `place_with(world, target, start, progress, random, sink)`. Each successful block write is visible to subsequent reads. The sink receives the mutable world and an `Effect` at the exact point vanilla requests it. The convenience method `place` collects effects into a vector when immediate access is unnecessary.
4. Save the owner's start using `progress.apply(start)`. It returns a fresh compound with the visited corridor spawner flags (`hps`). The geometry remains immutable. Preserve target order for a shared start because a placed spawner can change later draws. An error can leave writes, progress and the random stream partially advanced.

Rooms and crossings use world coordinates. Corridors and stairways rotate their local coordinates with the piece. The normal writable box spans the target's 16×16 columns from Y −63 through 319. Each intersecting piece checks the biome at the center of its expanded, clipped bounds and scans the shell for liquid. A dry shell can surround a wet interior. Interior checks use the first-free height from `OceanFloorWg`. Some random draws cover a whole corridor even when most of it is clipped.

## Effects and limits

- `Mark` queues a fence or wall torch for shape updates. The direct support post path can write a fence without a mark.
- `CaveSpiderSpawner` requests initialization immediately after the spawner write.
- `ChestMinecart` requests a cart at the center of the supplied rail block with the abandoned mineshaft loot table and the supplied signed loot seed.
- All stock output states are dry. The probe records any fluid tick request and expects none.

The caller owns entity insertion, block entity and entity NBT, loot handling and postprocessing. The isolated comparison does not cover overlapping starts, cross-family interactions, concurrent scheduling or complete decorated saves.

## Reproduce the stock comparison

Use a local 26.4 server JAR, JDK and prepared 26.4 data cache. Run from the repository root. The standalone probe creates a temporary game test world under the new ignored run directory and initializes a stock server level for chest minecart construction. It never enters the server tick loop. Keep the extracted libraries, world and NBT local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MineshaftBlockVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/mineshaft-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) MineshaftBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Mineshaft block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MINE_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib mineshaft_blocks:: -- --include-ignored
```

The probe uses the stock structure set to generate four starts. For seed 12345 the normal and mesa owner chunks are (1016, 1014) and (−375823, 1611193). For seed 0 they are (12, −13) and (54935, 1561164). For each start, stone and patterned caves cover every target in its bounding rectangle in increasing X then Z order. Flooded stone replacements, a blocking deep dark biome and carved terrain use the owner chunk only. The carved case captures the actual blocks, biome lookups and first-free ocean floor heights. Each case starts with fresh corridor flags.

Vanilla `StructureStart.placeInChunk` uses the stock writable box and a controlled level that records every write, mark, spawner access, cart and scheduled tick. The Rust test regenerates the start independently, checks ordered events and loot seeds, compares the draw count and next long, and checks spawner flags after each target. It also compares the render, falling block, support, liquid and air predicates for all 37,840 registered block states.

Across 728 target executions the comparison covers 197,702 block writes, 5,915 marks, 45 spawner requests, 30 carts and 144,607 counted random draws.
