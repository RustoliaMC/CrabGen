# Java 26.4 Overworld lava lakes

[Lake::load](../../versions/java-26-4/src/lake.rs) prepares the local
`minecraft:lake_lava` definition and its protection tags once per verified
block registry. Both `minecraft:lake_lava_surface` and
`minecraft:lake_lava_underground` dispatch to this configured feature.
Use the [placed modifier traversal](decoration.md) for position selection
and pass its current stream directly to `lake.place(world, at, random)`.
The 26.4 lake's `can_place_feature` predicate is always true. It needs
no structure query.

## Shape and writes

Positions are absolute block X, Y, Z. The candidate occupies X and Z
offsets −8 through +7, Y offsets −4 through +3. An origin at Y ≤ −60
returns false before drawing. The [shape](../../versions/java-26-4/src/lake/shape.rs)
uses 2,048 cells with three states, namely outside, interior and wall.
It draws four through seven ellipsoids. Each takes three doubles for
diameters and three more for centers. A cell strictly inside any
ellipsoid joins the interior. Its outside face neighbors form the wall.
Every pass scans X, Z, Y with Y fastest.

1. Validate the entire wall before changing the world. At or above
   origin Y, any liquid block disqualifies the candidate. Below origin
   Y the wall must be solid or exactly the configured source lava state.
   Flowing lava cannot substitute. A rejected lake retains its shape
   draws and issues no writes.
2. For interior cells outside `features_cannot_replace`, write source
   lava below origin Y and cave air at or above it. Every cave-air write
   requests a normal-priority cave-air **block tick** with delay zero,
   then marks above. No fluid tick is requested by this feature.
3. Visit the wall again. At or above origin Y draw a bounded integer in
   [0, 2) and skip on zero. Draw before checking the material. Below
   origin Y skip the draw. Replace solid blocks outside
   `lava_pool_stone_cannot_replace` with stone and mark above.
   This tag protects logs and leaves in addition to the ordinary
   exclusions. Same-state stone writes count.

`LakeWorld` extends `DepositWorld` with `schedule_block_tick`. The other
callbacks provide live reads, flag-2 writes and explicit marks. As for
disks, marking above visits the next two blocks upwards and stops on
the first air state. Marks can repeat or precede a later write at the
same location. Preserve their order separately from
[generic region marks](postprocess.md).

The protochunk discards block writes outside the build range. The
feature still schedules the cave-air tick. Route ticks by horizontal
chunk even for Y ≥ 320 and keep the first pending request for each
block type and position. On a failed callback discard the affected
working set. Validation rejection and valid attempts with no changes
are ordinary boolean results.

## Stock differential

[LakeVectors.java](../../test/vanilla/LakeVectors.java) invokes the
stock feature on eight controlled substrates at ten heights, then runs
both stock placement chains on [carved terrain](terrain-probe.md).
The controlled cases include source and flowing lava, upper water,
protected cells, partial cover, negative coordinates, horizontal region
boundaries and both build limits. The probe checks retained block ticks
and marks against real protochunk queues.

For the placed cases it preselects seed 12345 candidate centers likely
to pass rarity, restricting initial underground Y to below 48. It
resets the feature stream and runs the actual modifier chain on a 3×3
neighborhood for each center. The [Rust replay](../../versions/java-26-4/src/lake/tests/replay.rs)
regenerates those neighborhoods independently. Both sides start from
fresh carved terrain, omitting structures and earlier decorations.
The selected cases exercise behavior and do not estimate lake frequency.

| Cases | Calls | True | Writes | Block ticks | Marks | Counted draws |
|---|---:|---:|---:|---:|---:|---:|
| Controlled | 80 | 41 | 9,768 | 5,849 | 6,434 | 10,345 |
| Underground | 10 | 8 | 3,498 | 1,419 | 4,664 | 1,860 |
| Surface | 10 | 2 | 877 | 366 | 300 | 1,014 |

Rust matched each callback in order, every return value, draw count
and the next Java long. The controlled cases retained 1,560 cave-air
ticks at or above Y = 320. The placed cases had 1,106 repeat marks
within individual calls.

## Reproduction

Run from the checkout with PowerShell 7, JDK 25, [pilot](testing.md)
libraries and a [verified cache with reports](version-data.md) at
`test/runs/data-dev/26.4`. The local transcript had SHA-256
`ff5ee4e1ecdd2087f55baa990dfff690461cc6a8b36ffe5b16d7fa3985af9c7a`.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/lake-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/LakeVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" LakeVectors lake.txt
    if ($LASTEXITCODE) { throw "Stock lake placement failed" }
    Get-FileHash lake.txt
} finally {
    Pop-Location
}
$env:CRABGEN_LAKE_VECTORS = Join-Path $run.FullName lake.txt
cargo test --locked -p crabgen-java-26-4 --release --lib -j 3 --message-format short -- lake:: --include-ignored --nocapture
```
