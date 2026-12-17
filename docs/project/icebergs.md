# Java 26.4 frozen-ocean features

[Icebergs](../../versions/java-26-4/src/icebergs.rs) handles configured
features `minecraft:iceberg_packed`, `minecraft:iceberg_blue` and
`minecraft:blue_ice`. Compile once with `Icebergs::load(&pack, &blocks)`.
Call `rules.place(world, id, at, random)` inside the selected
[placement chain](decoration.md). Run these features on the live
neighborhood after the separate [frozen-ocean terrain extension](extensions.md).
An `OreWorld` provides the required reads and writes.

The two iceberg features use update flags 3. Blue ice patches use flags
2. None of their output states has a generic [post-processing target](postprocess.md).
No explicit tick or mark callback is required. Earlier writes affect
later shape checks and draws. Do not merge duplicate writes before
evaluating the subsequent operations.

## Generation order

- [Icebergs](../../versions/java-26-4/src/icebergs/berg.rs) preserve
  the supplied X and Z and start at sea level, Y = 63. The feature
  draws its snow, angle, dimensions and elongated-shape choices before
  scanning the upper part. The ascending scan uses X outermost, then Z,
  then Y. A rounded profile draws its radius for each candidate. An
  asymmetric X check precedes the distance test.
- Smooth the upper half in place, including existing icebergs and
  snow layers. An unsupported position clears itself and the block
  above. Iceberg material with at least three open sides is removed.
  Next build the submerged part downwards. Cut-outs can carve both
  halves and remove floating snow. The underwater cut-out loop draws a
  fresh stopping offset even for its terminating condition.
- An underwater blue ice patch needs Y ≤ 62, water at the candidate
  or directly below it, and packed ice adjacent in a direction other
  than down. A successful start writes blue ice and makes 200 growth
  attempts. Each attempt draws vertical displacement before X and Z
  offsets. Growth accepts air, water, packed ice or regular ice next
  to blue ice in any of the six directions.
- The horizontal read radius from each placed origin is at most 12
  blocks during iceberg smoothing and three for a blue ice patch.
  One chunk of neighbors on each side covers both.

## Floating-point boundary

[Radius calculations](../../versions/java-26-4/src/icebergs/geometry.rs)
use stock single precision, with double-precision rotated distances.
Only a strictly negative distance is inside. At seed 12345, chunk
(1030, 1022), the platform sine on Windows differed from stock by one
unit in the last place. An on-radius point at local (−4, −7, 0) was
classified inside and altered all subsequent random draws.

[The shared rotation helper](../../crates/crabgen-worldgen/src/iceberg.rs)
reduces the bounded angle to its nearest quadrant and uses compensated
series arithmetic once per rotation. The pilot boundary now yields
exactly zero. A separate check of the northern halo at (1033, 1007)
also resolved a one-bit cosine difference. The regression test fixes
both angle inputs and stock component bits. This evidence covers the
tested rotations. It does not establish bit identity to every JVM
intrinsic for arbitrary angles.

A host can call `crabgen_engine::iceberg_rotation(angle)` once for the
body and once for the cutout. It returns cosine first, then sine. Keep
the full precision of the angle draw and compute the rotated distance
in double precision. Both callers must distinguish a zero result from
a negative result before taking any further random draws.

## Stock comparison

[IcebergVectors.java](../../test/vanilla/IcebergVectors.java) runs direct
calls on four controlled backgrounds and a separate 512 × 512 block
trial over the [pilot](vanilla-26.4.md) area. The
[Rust replay](../../versions/java-26-4/src/icebergs/tests/replay.rs)
matches each write in order, the slot result, counted draws and the
next Java long.

| Feature | Controlled calls | True | Writes | Counted draws |
|---|---:|---:|---:|---:|
| Packed iceberg | 64 | 64 | 51,472 | 1,335,473 |
| Blue iceberg | 64 | 64 | 51,472 | 1,335,473 |
| Blue ice patch | 64 | 12 | 709 | 14,400 |

The square uses seed 12345 and center chunks 1008 through 1039 on both
axes. Process centers west to east, then north to south. Both sides
independently generate [carved terrain](terrain-probe.md) with structures
off and only these three decoration features enabled. Biome selection
uses the full 3×3 neighborhood. Shared writes persist across centers.

| Feature | Selected slots | True | Writes | Counted draws |
|---|---:|---:|---:|---:|
| Packed iceberg | 812 | 57 | 68,036 | 1,438,107 |
| Blue iceberg | 812 | 2 | 1,746 | 47,892 |
| Blue ice patch | 812 | 189 | 17,868 | 415,418 |

All 2,436 selected slots and 87,650 writes matched. Blue iceberg
placements succeeded at (1019, 1010) and (1026, 1031). Both sides kept
three live rows of 34 chunks and retired each row after its final
possible writer. All 113,639,424 final state IDs agreed across the
34 × 34 area including the one-chunk halo.

### Stopped saves

A separate diagnostic retained the last write per position inside the
32 × 32 centers and compared the corresponding palettes in the two
stopped frozen pilot saves using [compare.py](../../test/vanilla/compare.py).
Of 76,341 distinct positions, 75,421 matched run 02 and 75,681 matched
run 03. Differences included snow over air, frozen water, prismarine
bricks, magma and differing iceberg boundaries. These full saves
include structures, additional features and a different execution
history. The isolated slot comparison cannot identify the cause of
each final difference.

## Reproduction

From the repository root use PowerShell 7, JDK 25, [pilot](testing.md)
libraries and the [cache with reports](version-data.md) prepared at
`test/runs/data-dev/26.4`. Allow about 230 MB of local storage for the
two generated files. The binary stores big-endian state IDs in ascending
chunk Z then chunk X, and within a chunk in X-fastest, then Z, then Y
order beginning at −64.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/icebergs-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/IcebergVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" IcebergVectors ice.txt ice.bin
    if ($LASTEXITCODE) { throw "Stock iceberg placement failed" }
    Get-FileHash ice.txt,ice.bin
} finally {
    Pop-Location
}
$env:CRABGEN_ICEBERG_VECTORS = $run.FullName
cargo test --release --locked -p crabgen-java-26-4 --lib -j 3 --message-format short -- icebergs:: --include-ignored --nocapture
```

| Local output | SHA-256 |
|---|---|
| `ice.txt` | `853d98d667d4ed59acf2694d14f554d3434c994c0b3e24785d88bb7bae23a0c2` |
| `ice.bin` | `ef7221b1166480750866441d80797fcb907be259afc246244b5fdbe24fa40129` |
