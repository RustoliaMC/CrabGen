# Woodland mansions in Java Edition 26.4

Build `mansions::Mansions::overworld(data, registry, seed, biomes, placements)?` once per normal world. The provider indexes [template dimensions](templates.md) and discards the decoded blocks. Query `in_chunk([cx, cz])?` for the optional [start and ordered children](pieces.md) before placement. Use its inclusive bounding box with the normal eight-chunk reference neighborhood. A mansion contributes no terrain density adjustment.

## Floor plan and layout

The [shared layout](../../crates/crabgen-worldgen/src/mansions.rs)
resolves dimensions and biome tags from the supplied release. The
[26.3 provider](selected-structures-26.3.md#woodland-mansions) supplies
its own placement grid and cache.

The placement table checks triangular spread. The start candidate uses local X and Z equal to seven. The chosen rotation determines which four base terrain columns to sample at five-block intervals. Take their lowest occupied height, reject heights below 60, then check the biome at the resulting point.

The layout continues on the seeded random stream that selected the rotation. Every query owns its own plans and stream.

1. Build an 11 by 11 grid with recursive hallways and close gaps in row order until stable. The first two floors share this footprint. Shuffle the room cells separately for each floor and group adjacent cells into single, double and square rooms. Mark one owner per group and prefer a doorway against a hall.
2. Try an accessible second-floor double room for the staircase. Keep third-floor rooms within the base footprint. The carpeted landing stays open where it meets the hallway. An unavailable stair route can leave the third floor empty.
3. Emit the entrance, trace the perimeter of each floor, then add roofs, edges and corners. Use local floor elevations of 0, 8 and 19. The roof bases are 16 and 27 blocks above the start.
4. Add each floor's corridors and carpets, then partitions, doors and room templates. A secret single room still consumes the initial regular room draw. Compose each local turn with the mansion rotation, mirror the template in its own frame and serialize its transformed box. The piece tag stores the short template name.

The provider stops before the foundation pass, template processors, block writes, marker handling, loot and entity creation.

## Local evidence

The stock Java probe scans both frozen pilot squares and their eight-chunk halos. Neither footprint has a mansion placement candidate. The probe also selects natural triangular-grid candidates for seed 12345 outside the pilot areas. The comparison matched all 32 rejections and 24 accepted starts, including all four rotations, the 73 template names and 13,210 ordered child tags. It checks generation points and full start compounds as well as the union of the piece boxes.

Synthetic tests check room group ownership, footprints and stair connections across 256 layout streams. A separate test checks rotation, mirroring, signed coordinates and a missing template.

Run the stock comparison from the repository root with PowerShell, a prepared [data cache](version-data.md), the unmodified server JAR and the reference JDK selected by `JAVA_HOME`. Extracted files and local probe vectors stay under the ignored runs directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MansionVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/mansions-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe mansions.nbt
    if ($LASTEXITCODE -ne 0) { throw "Mansion probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MANSIONS = Join-Path $run.FullName mansions.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib mansions::tests::stock_mansions -- --include-ignored
```
