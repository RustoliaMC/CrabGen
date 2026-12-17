# Fresh normal Overworld terrain in Java 26.4

The [terrain provider](../../crates/crabgen-worldgen/src/terrain.rs) produces
blocks, saved biome IDs and postprocessing flags in memory. Each array holds
98,304 values with X fastest, then Z, then Y from −64 to 319. A section is
a contiguous slice of 4,096 cells. IDs belong to the generating world's
[block registry](../../crates/crabgen-data/BLOCKS.md) and biome table.

## Calling the provider

1. Use the [local 26.4 profile](version-data.md) including reports.
   Construct `Terrain::overworld(&data, seed)` once. Share immutable
   definitions and registries across the world's workers.
2. Call `terrain.worker()` on each worker thread. Reuse the worker across
   chunks to retain memoized corners, quart biome columns and scratch space.
   Inputs to `generate_terrain([x, z])` are absolute chunk coordinates.
3. Compare `worker.uncarved([x, z])` separately to isolate failures in
   material rules from the effect of a [carving mask](carvers.md).
   The mask uses a 17 × 17 source neighborhood. The pinned normal
   Overworld marks bedrock as uncarvable.
4. Recompute [heightmaps](heightmaps.md) from the appropriate state buffer
   after all block changes. Preserve pending fluid updates for later use.
5. To test the terrain influence of known pieces and junctions, pass a
   [structure adjustment](beardifier.md) to `worker.with_structures`.
   This changes the terrain shape without placing structure blocks. Keep
   the [partial record](terrain-records.md) separate from a completed save.

## What happens to a column

[Density and biomes](density-26.4.md) supply terrain values and biome labels.
[Aquifers](aquifers.md) choose air, solid and fluid positions. Gradients
compare the highest non-air indices in adjacent columns, clipped to the
chunk edges. The biome one block above that original top selects any
[surface extension](extensions.md).

Apply the eroded badlands extension before material selection. Walk down each
column, tracking stone depth above, distance to the lower ceiling and the
first fluid height. The [compiled rule tree](../../crates/crabgen-worldgen/src/material.rs)
selects the first successful result in registry order. This covers the
bedrock floor, [ore veins](veins.md), [surface layers](surface.md) and
underground materials. For a carved solid, recheck the aquifer at density
zero. A cut exposing dirt may trigger a second rule evaluation at floor
depth one. Place frozen ocean extensions last and skip carved cells on
writeback. No scheduled update is simulated.

## Reproduce the block comparison

Use the [stock terrain probe](terrain-probe.md) to create all six transcripts.
In the same PowerShell session at the repository root run

```powershell
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
foreach ($set in 'chunks','boundary','special') {
    $env:CRABGEN_TERRAIN = Join-Path $run.FullName "terrain-$set.txt"
    cargo test --locked --release -p crabgen-java-26-4 --test terrain -- --ignored --exact stock_terrain
    if ($LASTEXITCODE -ne 0) { throw "Uncarved mismatch in $set" }
    $env:CRABGEN_TERRAIN = Join-Path $run.FullName "terrain-$set-carved.txt"
    cargo test --locked --release -p crabgen-java-26-4 --test terrain -- --ignored --exact stock_carved
    if ($LASTEXITCODE -ne 0) { throw "Carved mismatch in $set" }
}
```

On Windows x86-64, both modes matched all 7,471,104 sampled state IDs
and flags per mode. The 8 pilot, 48 boundary and 20 targeted cases cover
73 distinct seed and chunk combinations after removing three repeats.
Each mode therefore checks 7,176,192 unique positions. Tests fail on a
missing value or disagreement and print the first location for each pair
of different block names.

These comparisons use an empty structure context. They exclude legacy
blending, decoration, light, entities, spawn and save publication. A chunk
from this pass alone must never be labeled complete in a playable save.

## Two complete squares

The optimized interpolation path also matched all 201,326,592 carved
state IDs and update flags from the same Java probe in two complete
512 × 512 block squares. The first uses seed 12345 around (16384, 16384)
and the second seed zero around the origin. These are the same coordinates
as the [saved biome checks](density-26.4.md#saved-biome-checks).
This comparison stops at vanilla's terrain stage before feature writes.

In the session above use a fresh output name. The input order is Z outer,
X inner. The output takes about half a gigabyte of local storage.

```powershell
Push-Location $run.FullName
try {
    @'
with open('squares.txt', 'x') as out:
    for seed, start in [(12345, 1008), (0, -16)]:
        for z in range(start, start+32):
            for x in range(start, start+32):
                print(seed, x, z, file=out)
'@ | python -
    if ($LASTEXITCODE -ne 0) { throw 'Failed to create square input' }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $terrain squares.txt squares-carved.txt --carvers
    if ($LASTEXITCODE -ne 0) { throw 'Square probe failed' }
    $expected = 'C80452799444C742234874DCDAD5E02CC609F720494A8AFEDBF777B1475AAEB3'
    if ((Get-FileHash squares-carved.txt -Algorithm SHA256).Hash -ne $expected) { throw 'Unexpected transcript' }
} finally {
    Pop-Location
}
$env:CRABGEN_TERRAIN = Join-Path $run.FullName squares-carved.txt
cargo test --locked --release -p crabgen-java-26-4 --test terrain -- --ignored --exact stock_carved
```

## Amplified and Large Biomes

`Terrain::with_preset` selects the stock noise settings once per world.
The density router, material rules and spawn targets all use that selection.
The multi-noise biome parameter list is still the Overworld list. Superflat
uses a separate fixed layer generator.

The carved probe matched all 18,874,368 state IDs and update flags across
both presets, with matching biome names at every block. The 96 chunks per
preset include region edges, distant terrain, signed seed limits and
coordinates close to the world border. This test precedes structure
adjustments, decoration and saving.

With the same classpath and working directory as the square probe, generate
two new transcripts and run the optional comparison from the repository root.

```powershell
Push-Location $run.FullName
try {
    @'
pairs=[(0,0),(-1,0),(0,-1),(-1,-1),(1,1),(6,-2),(31,31),(32,31),(-33,-32),(-32,-32),(1024,1024),(803,971),(494496,298275),(382850,-457023),(1874998,-1874998),(-1874998,1874998)]
with open('presets.txt','x') as f: f.write("".join(f"{seed} {x} {z}\n" for seed in (0,12345,-1,1,-(1<<63),(1<<63)-1) for x,z in pairs))
'@ | python -
    if ($LASTEXITCODE) { throw 'Failed to create preset input' }
    foreach ($key in 'amplified','large_biomes') {
        & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $terrain presets.txt "$key.txt" --carvers --preset $key
        if ($LASTEXITCODE) { throw "Failed to sample $key" }
    }
} finally {
    Pop-Location
}
$env:CRABGEN_PRESETS = $run.FullName
cargo test --release --locked -p crabgen-java-26-4 --test terrain -- --ignored --exact stock_noise_presets
```
