# Stronghold layout in Java Edition 26.4

Build `stronghold::Strongholds::overworld(data, seed, biomes, placements)?` once per normal Overworld. The provider resolves all 128 locations and their biome eligibility. `positions()` exposes the relocated positions in ring order. `in_chunk([cx, cz])?` returns an optional [pre-placement start](pieces.md). It generates the piece list only when needed.

Pass each generated start to the same eight-chunk reference collection as other structures. The structure box is the union of all pieces inflated by 12 blocks. [Density selection](jigsaw.md) uses the original piece boxes with the bury adjustment, zero ground delta and no junctions. The start tags describe unprocessed pieces. Doors, corridors, loot, spawners, blocks and the portal itself still require the block placement stage.

## Reproduction details

The [shared layout and ring algorithms](../../crates/crabgen-worldgen/src/stronghold.rs)
use the calling provider's settings. The 26.4 adapter checks the cache
version before resolving all positions. The [26.3 provider](selected-structures-26.3.md#strongholds)
resolves searches on demand with the preferred and eligible tags from
its own cache.

- A world-seeded legacy stream drives the distance and angle sequence. Each relocation forks the stream before the next position is chosen. A fresh climate cursor scans a 57 by 57 quart grid at Y zero, with X changing fastest. The resolver reservoir-samples preferred quarts without drawing for the first match. With no match it retains the initial ring position.
- The eligibility check samples the selected chunk's minimum X and Z at Y zero. The preferred biome tag for relocation is distinct from the tag for accepting a start.
- Layout attempts seed a fresh large-feature stream at the owner chunk. The initial staircase forces a five-way crossing. Later choices use the ordered weighted types, depth restrictions, remaining quotas and preceding successful draw. A failed collision test can fall through to another type on the same draw. Repeated types and types gated by depth trigger a new draw.
- A library can shrink when blocked above. A short filler can terminate inside the first nearby room. Process the pending pieces by random index while retaining the order of the rest. Retry a layout without a portal using the next seed. Shift successful layouts below sea level before serializing them.

## Stock comparison

The unmodified 26.4 probe resolves every ring position for seeds 12345 and 0. Both frozen 512-block squares and their eight-chunk halos contain zero stronghold owners. The comparison therefore uses the 256 actual starts at their natural locations.

Rust matched all positions in order, acceptance, generation points, adjusted boxes and full typed start tags for all 41,889 pieces. This includes 256 portal rooms, 508 libraries and 4,272 fillers. The 1,280 terrain hashes covering 5,898,240 sampled float values matched Java for each isolated start at the owner and four axial offsets two chunks away. A separate test at seed 12345 and chunk (803, 971) checks that the failed first layout restarts with the next seed.

Use a prepared [data cache](version-data.md) and a local unmodified server JAR. Run this PowerShell block from the repository root with `JAVA_HOME` pointing at the reference JDK. Extracted dependencies, local worlds and probe vectors stay in the ignored run directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/StrongholdVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/stronghold-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe stronghold.nbt
    if ($LASTEXITCODE -ne 0) { throw "Stronghold probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_STRONGHOLD = Join-Path $run.FullName stronghold.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib stronghold::tests::stock_strongholds -- --include-ignored
```
