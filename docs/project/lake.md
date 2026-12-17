# Java 26.4 Overworld lava lakes and sulfur pools

[Lake::load](../../versions/java-26-4/src/lake.rs) prepares both lake
definitions and their shared protection tags once per verified block
registry. Both `minecraft:lake_lava_surface` and
`minecraft:lake_lava_underground` dispatch to `minecraft:lake_lava`.
Use the [placed modifier traversal](decoration.md) for position selection
and pass its current stream directly to `lake.place(world, at, random)`.
The lava lake's `can_place_feature` predicate is always true. It needs
no structure query.

## Shared shape and lava writes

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

## Sulfur pools

The `minecraft:sulfur_pool` [sequence](branches.md) has two children.
Use `lake.place_sulfur(world, at, random, &freeze)` for the first
configured terminal, `minecraft:sulfur_pool#/features/0/feature`.
Its live world must implement both `LakeWorld` and `FreezeWorld`.

1. Draw the same 16 × 16 × 8 shape. Accept source water in the lower
   wall in place of source lava. Reject the whole pool when any wall
   position contains a sulfur spike. An interior spike alone does not
   trigger this check.
2. Fill the lower interior with source water and the upper interior
   with cave air. Keep the same exclusions, cave-air tick requests,
   marks and lining draws as lava. The barrier material is sulfur.
3. Visit the entire X/Z footprint at **origin Y**, including existing
   water outside the ellipsoids. The new water lies below this level.
   Use the same [temperature and light rules](../../versions/java-26-4/src/freeze.rs)
   as the top-layer feature with the biome sampled at the tested
   position. Source water can freeze when temperature is below 0.15
   and block light is below 10. The lake skips the shore exposure test.
4. On success continue the sequence with the placed scan and
   [simple block](simple-blocks.md) child. It searches down up to four
   blocks for a solid surface with source water on top. A successful
   scan places wet potent sulfur. Failure here leaves earlier lake
   writes in place and can make the sequence return false.

The shared block write path can call `lake::potent_sulfur` to
construct a fresh block entity. All five states use the same initial
payload with the namespaced ID, position, empty components and an
integer `countdown` of −1. Eruptions and gameplay ticks are outside
the generation pass.

## Stock lava differential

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

## Stock sulfur differential

[SulfurPoolVectors.java](../../test/vanilla/SulfurPoolVectors.java)
invokes the stock water lake, the whole configured sequence and the
complete placement chain. The direct lake and sequence share the same
160 fixtures. These cover ten origin heights, partial stone cover,
protected blocks, source and flowing water, lava, spikes and existing
corner water under cold and warm conditions. The cold cases exercise
light levels 0, 9 and 10. The placed cases use 16 synthetic sulfur cave
chunks at (−8, 7) through (7, −8), alternating seeds 12345 and 0. The
surface is level sulfur with occasional spikes. Each chunk shares live
writes between the 256 placement attempts. The placed draw counts
include seeding the decoration stream.

| Cases | Calls | True | Writes | Block ticks | Marks | Counted draws |
|---|---:|---:|---:|---:|---:|---:|
| Water lake | 160 | 84 | 28,988 | 15,096 | 12,194 | 21,259 |
| Full sequence | 160 | 61 | 29,049 | 15,096 | 12,194 | 21,259 |
| Placed sulfur pool | 16 | 11 | 28,238 | 13,036 | 7,960 | 36,723 |

The [sulfur replay](../../versions/java-26-4/src/lake/tests/sulfur.rs)
compares ordered writes, normal-priority cave-air tick requests,
marks, return values, counted draws and the following signed long.
Both direct groups froze 14 existing water blocks. The sequence and
placed groups wrote 61 and 63 potent sulfur blocks respectively.
The probe separately checks the six saved fields from fresh block
entities for all five potent sulfur states. These synthetic trials
do not measure the natural distribution of sulfur pools.

## Reproduction

Run from the checkout with PowerShell 7, JDK 25, [pilot](testing.md)
libraries and a [verified cache with reports](version-data.md) at
`test/runs/data-dev/26.4`. These transcript hashes were recorded locally.

| File | SHA-256 |
| --- | --- |
| `lake.txt` | `ff5ee4e1ecdd2087f55baa990dfff690461cc6a8b36ffe5b16d7fa3985af9c7a` |
| `pools.txt` | `b19c4591c220cdf7f4e23c3dc7bf5eaa3476a286aece274f07f1c1b6e56ae4f7` |

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/lake-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/LakeVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
$probes += @("test/vanilla/BranchVectors.java", "test/vanilla/SulfurPoolVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx2g -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp $classes LakeVectors lake.txt
    if ($LASTEXITCODE) { throw "Stock lake placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp $classes SulfurPoolVectors pools.txt
    if ($LASTEXITCODE) { throw "Stock sulfur pool placement failed" }
    Get-FileHash lake.txt,pools.txt
} finally {
    Pop-Location
}
$env:CRABGEN_LAKE_VECTORS = Join-Path $run.FullName lake.txt
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SULFUR_POOL = Join-Path $run.FullName pools.txt
cargo test --locked -p crabgen-java-26-4 --release --lib -j 3 --message-format short -- lake:: --include-ignored --nocapture
```
