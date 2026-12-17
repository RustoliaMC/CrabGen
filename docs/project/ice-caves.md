# Java 26.4 ice cave decoration

[IceCaves](../../versions/java-26-4/src/ice_caves.rs) compiles
`minecraft:large_icicle`, `minecraft:icicle_cluster` and
`minecraft:ice_crevasse`. Initialize with `IceCaves::load(&pack, &blocks)`
and call `rules.place(world, id, at, random)` from the
[placement traversal](decoration.md). Each call consumes the existing
counted stream. Preserve the wrapper across slots in the chunk so that
a spare Gaussian survives reseeding.

All three operate on a live [OreWorld](../../versions/java-26-4/src/ores.rs)
with flags 2. None of the output states needs a generic postprocessing
mark. No explicit tick or mark is scheduled by these features. A
one-chunk halo covers the horizontal reads and writes.

## Placement rules

- [Large icicles](../../versions/java-26-4/src/ice_caves/large.rs)
  require an open span of at least four blocks between eligible ends.
  Cave height limits the initial radius. The two packed ice profiles
  share a wind vector when both qualify. The maximum offset is 16 minus
  the original radius. Find both anchors before writing either profile,
  shrinking a radius if its sampled circumference is unsupported.
  Grow the descending profile first. The ascending profile also obeys
  the original `WORLD_SURFACE_WG` of the unshifted column.
- [Icicle clusters](../../versions/java-26-4/src/ice_caves/column.rs)
  scan a 13 × 13 footprint in X then Z order. The starting position may
  be water, but an individual hanging icicle requires air and a packed
  ice ceiling. The original floor limits the height even though this
  profile only grows down. The zero wetness, floor chance and merge
  checks still consume draws. Only the first block is attached. A
  one-block icicle is an attached tip.
- [Crevasses](../../versions/java-26-4/src/ice_caves/crevasse.rs) follow
  two eight-step branches starting in opposite directions. Even a step
  with no eligible surface consumes its steering draws. Keep the first
  depth for each X, Z pair and retain only the origin-connected area
  after discarding columns with steep neighbors. A footprint needs at
  least ten columns. Carve in ascending X then Z order, sealing exposed
  sides and filled bottoms with the original surface material. Stop a
  dry cut beside a fluid. A column with at least one carved position
  receives a brittle ice cap.

The wind and anchor probes use the verified [carver trigonometry
table](../../versions/java-26-4/src/carvers/geometry.rs). Crevasse
motion uses double-precision trigonometry on single-precision angles.
The tested cases cover those paths. The platform power, logarithm and
trigonometric functions could still differ from Java at other rounding
boundaries.

## Stock comparison

[IceCaveVectors.java](../../test/vanilla/IceCaveVectors.java) and
[the Rust replay](../../versions/java-26-4/src/ice_caves/tests.rs)
compare ordered writes, boolean results, draw counts and the next long.
Controlled scenes exercise wind, clipping, lava, water, irregular
ceilings, slopes, disconnected footprints and edge sealing. Each scene
runs 12 streams.

| Direct feature | Calls | True | Calls with writes | Writes | Counted draws |
|---|---:|---:|---:|---:|---:|
| Large icicle | 108 | 72 | 72 | 77,227 | 16,973 |
| Icicle cluster | 108 | 96 | 60 | 2,628 | 94,154 |
| Ice crevasse | 84 | 48 | 48 | 13,947 | 4,188 |

The terrain trial uses seed 12345 over 12 × 12 center chunks from
(74, −134) to (85, −123), with a one-chunk halo. Java locates the
area by sampling for the ice caves biome. Both sides independently
generate [carved terrain](terrain-probe.md) without structures and
retain live writes across centers. Process centers west to east, then
north to south. Only the three listed features run in this trial.

| Placed feature | Selected slots | True | Slots with writes | Writes | Counted draws |
|---|---:|---:|---:|---:|---:|
| Large icicle | 121 | 8 | 8 | 448 | 20,755 |
| Icicle cluster | 121 | 8 | 7 | 140 | 20,641 |
| Ice crevasse | 121 | 5 | 5 | 1,374 | 6,170 |

All 363 slots and 1,962 writes agreed. Positive examples include large
icicles at (82, −134), an icicle cluster at (77, −132) and a crevasse
at (79, −132). Additional feature placements in a full generation pass
can alter the initial terrain and later results.

## Reproduction

Use PowerShell 7, JDK 25, [pilot libraries](testing.md) and the
[local cache with reports](version-data.md) in `test/runs/data-dev/26.4`.
The local reference transcript SHA-256 was
`20d369f1e2faf35fd49861db0ac98d6cf22a46497a3142fefc7d674b5158c9ef`.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/ice-caves-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/IceCaveVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" IceCaveVectors ice-caves.txt
    if ($LASTEXITCODE) { throw "Stock ice-caves placement failed" }
    Get-FileHash ice-caves.txt
} finally {
    Pop-Location
}
$env:CRABGEN_ICE_CAVE_VECTORS = Join-Path $run.FullName ice-caves.txt
cargo test --release --locked -p crabgen-java-26-4 --lib -j 3 --message-format short -- ice_caves:: --include-ignored --nocapture
```
