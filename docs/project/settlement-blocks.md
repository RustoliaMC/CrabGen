# Village and abandoned camp placement in Java Edition 26.4

[SettlementBlocks](../../versions/java-26-4/src/settlement_blocks.rs) takes the ordered children of a [jigsaw start](jigsaw.md). It shares the [template engine](template-blocks.md) with other structures. The stock cache contains 483 village and 297 abandoned camp templates.

## Integration

Build `SettlementBlocks::overworld(data, registry)` once. Pass each linked start to `place_with(world, target, start, random, sink, feature)` in reference order. Keep the same counted stream for all starts in the structure's decoration slot. Children retain their saved positions, bounds, ground deltas and junctions.

- `sink` receives the same immediate template effects used for other structures. Load `BlockEntity` at the time of the request. A later waterlogged write may update the same block. Continue to handle fluid ticks and `Changed` requests in order.
- `PoolEntity` carries the transformed integer clipping anchor, placement NBT and a flag indicating whether the mob needs structure spawn finalization. The payload has a transformed double-precision `Pos`, a rotation, a transformed `block_pos` when present, and no original UUID. The anchor can differ from the block containing the final position, as on the desert camel template. Rotation and mirroring each wrap the input yaw independently. A cushion can have a placement yaw of −450°. Later save and reload behavior belongs to the entity layer.
- `feature` receives the live world, a namespaced **placed feature** ID, the piece origin and the same mutable random stream. Run the placed feature synchronously so later templates see the writes and draws. The callback can propagate a caller-specific error type implementing `From<template_blocks::Error>`.

For legacy templates, a 3×3 neighborhood centered on the target covers the required live blocks, including neighboring water sources. Only the target's frozen, first-free `WorldSurfaceWg` layer is sampled. Individual configured features have their own neighborhood requirements.

## Processor order

1. Rotate the position, then substitute the connector's local final state. Discard structure void.
2. Run the piece's rule list before projecting to terrain. The provider handles empty lists and all 16 farm, street, moss and zombie village lists. Block, exact state, tag and random block tests use the current input. A location predicate sees the live block at the original translated position. The first match wins. The random source is a legacy generator seeded by this position, independent of the decoration stream.
3. Terrain-matching paths set Y to `WorldSurfaceWg − 1 + local_y`. No processor moves a block horizontally or depends on a skipped block's result. The provider therefore skips out-of-target columns before these reads and applies vertical clipping after projection.
4. Ignore structure blocks and air, then rotate the output state and apply the template. Stock legacy pool elements have known shapes and preserve water. Wet campfires lose their lit state.

## Reproduce the comparison

Run from the repository root with a JDK, a local 26.4 server JAR and the prepared cache. The [probe](../../test/vanilla/SettlementBlockVectors.java) shares the [trial chamber recorder](../../test/vanilla/TrialBlockVectors.java). It initializes stock entity classes using the game test runtime without entering the tick loop. Keep the extracted files and fixture local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/SettlementBlockVectors.java).Path
$recorder = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/settlement-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $recorder $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) SettlementBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Settlement block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SETTLEMENT_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib settlement_blocks:: -- --include-ignored
```

The nine natural starts include the snowy village at (1007, 1045) for seed 12345 and the forest and savanna camps at (11, −11) and (19, 11) for seed 0. Six further seed 12345 locations cover all village climates and an additional forest camp. Each start uses controlled live terrain with water, ice, soil and air. Writes persist across the ordered targets. The Java probe uses vanilla start placement and stock template pieces. It replaces only feature dispatch with a recorder that consumes one test draw. This tests the feature position, ID, stream and order independently of its configured implementation.

The 745 children include 435 terrain-matching pieces. Across 631 target calls, the replay covers 31,010 writes, 2,839 water tick requests, 98 raw block entity assignments, 103 resident requests and 57 feature dispatches. It compares full saved starts, coordinates and states in order, explicit delays, exact load inputs, resident IDs and placement poses, finalization flags, feature calls, decoration draw counts and next longs. Java records write flags for diagnosis. `OreWorld` exposes positions and states only.

Each target also includes `defaults` for block entity creation and `entities` for explicit load inputs and normalized saves. The separate save-layer checks own normalization. Configured feature writes, resident equipment and other finalization results, sound and game events, and the complete decorated world remain outside this placement replay.
