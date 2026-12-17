# Java 26.4 crevasses, icicles, dripstone and sulfur spikes

[IceCaves](../../versions/java-26-4/src/ice_caves.rs) compiles
`minecraft:large_icicle`, `minecraft:icicle_cluster` and
`minecraft:ice_crevasse`, along with the block formations in dripstone
and sulfur caves. Initialize with `IceCaves::load(&pack, &blocks)`.
Run `rules.place(world, terminal.id, at, random)` inside the
[placement traversal](decoration.md) after resolving
[selectors](../../versions/java-26-4/src/branches.rs).
`rules.supports(id)` recognizes the six standalone configured features
and four inline `minecraft:speleothem` terminals. The parent IDs
`minecraft:pointed_dripstone` and `minecraft:sulfur_spike` are selectors.
Let `Branches::visit` choose a child, perform its environment scan and
apply the vertical offset. Each call consumes the existing
counted stream. Preserve the wrapper across slots in the chunk so that
a spare Gaussian survives reseeding.

All profiles operate on a live [OreWorld](../../versions/java-26-4/src/ores.rs)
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
table](../../crates/crabgen-worldgen/src/carvers/geometry.rs). Crevasse
motion uses double-precision trigonometry on single-precision angles.
The tested cases cover those paths. The platform power, logarithm and
trigonometric functions could still differ from Java at other rounding
boundaries.

- Large dripstone uses the same wind and anchoring rules as the large
  icicle. Its base is dripstone block and its replaceable set comes
  from `#minecraft:dripstone_replaceable_blocks`.
- [Paired clusters](../../versions/java-26-4/src/ice_caves/spikes/cluster.rs)
  of dripstone and sulfur can place points at both ends of an open
  column. Resolve overlaps by splitting the available height, then
  clip each tip to the air or water remaining. A boolean draw controls
  whether meeting ends join. Dripstone also draws wetness before density
  and may replace a floor with water. The pool lowers the effective
  floor for the rest of that column.
- [Individual spikes](../../versions/java-26-4/src/ice_caves/spikes.rs)
  resolve support independently of the selector's search direction.
  When both ends qualify, one boolean draw decides the direction.
  Spread base material outward before drawing the chance for a second
  block. A point takes its waterlogged property from the live fluid.
  The stock sulfur replacement tag includes sulfur itself. Preserve
  repeated writes even where the absolute state ID stays the same.

## Stock comparison

[IceCaveVectors.java](../../test/vanilla/IceCaveVectors.java) and
[the Rust replay](../../versions/java-26-4/src/ice_caves/tests.rs)
compare ordered writes, boolean results, draw counts and the next long.
Controlled scenes exercise wind, clipping, lava, water, irregular
ceilings, slopes, disconnected footprints and edge sealing. Each scene
runs 12 streams. The two single-point selectors exercise their nested
placements even in these controlled scenes.

| Direct feature | Calls | True | Calls with writes | Writes | Counted draws |
|---|---:|---:|---:|---:|---:|
| Large icicle | 108 | 72 | 72 | 77,227 | 16,973 |
| Icicle cluster | 108 | 96 | 60 | 2,628 | 94,154 |
| Ice crevasse | 84 | 48 | 48 | 13,947 | 4,188 |
| Large dripstone | 108 | 24 | 24 | 3,708 | 2,156 |
| Dripstone cluster | 108 | 96 | 60 | 22,897 | 98,050 |
| Pointed dripstone | 108 | 48 | 48 | 254 | 664 |
| Sulfur spike cluster | 108 | 96 | 36 | 14,166 | 101,028 |
| Sulfur spike | 108 | 36 | 36 | 217 | 534 |

The terrain trial uses seed 12345 over three 12 × 12 chunk squares.
The stock probe samples for each cave biome before choosing a square.
Both implementations independently generate [carved terrain](terrain-probe.md)
without structures and retain live writes across centers. A rolling
window keeps one row of neighbors on each side of the active center
row. Process centers west to east, then north to south. The table gives
the northwest chunk of each square. Other decoration features are
disabled.

| Northwest | Placed feature | Slots | True | Slots with writes | Writes | Counted draws |
|---|---|---:|---:|---:|---:|---:|
| (74, −134) | Large icicle | 121 | 8 | 8 | 448 | 20,755 |
| (74, −134) | Icicle cluster | 121 | 8 | 7 | 140 | 20,641 |
| (74, −134) | Ice crevasse | 121 | 5 | 5 | 1,374 | 6,170 |
| (−134, −122) | Large dripstone | 144 | 47 | 47 | 4,747 | 18,322 |
| (−134, −122) | Dripstone cluster | 144 | 79 | 79 | 46,528 | 193,382 |
| (−134, −122) | Pointed dripstone | 144 | 132 | 132 | 8,504 | 897,671 |
| (74, 38) | Sulfur spike cluster | 116 | 61 | 58 | 18,416 | 124,904 |
| (74, 38) | Sulfur spike | 116 | 79 | 79 | 4,499 | 712,237 |
| (74, 38) | Large icicle | 4 | 0 | 0 | 0 | 637 |
| (74, 38) | Icicle cluster | 4 | 0 | 0 | 0 | 547 |
| (74, 38) | Ice crevasse | 4 | 0 | 0 | 0 | 192 |

All 1,039 slots and 84,656 writes agreed. The replay included 233 pool
water writes, 4,745 waterlogged points and 281 merged tip writes.
Positive examples include a crevasse at (79, −132), large dripstone at
(−127, −122) and sulfur spikes at (78, 42). Additional placements in
a full generation pass can alter the initial terrain and later results.

## Reproduction

Use PowerShell 7, JDK 25, [pilot libraries](testing.md) and the
[local cache with reports](version-data.md) in `test/runs/data-dev/26.4`.
The local reference transcript SHA-256 was
`46062e3effa5db67b46330a3151b446332a69c310dc496d4af89c3ccc194c79a`.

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
