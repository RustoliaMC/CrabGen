# Java 26.4 top-layer freezing and snow

[Freeze](../../versions/java-26-4/src/freeze.rs) implements the normal
Overworld configured feature `minecraft:freeze_top_layer`. Compile once
with `Freeze::load(&pack, &blocks)` and reuse it across seeds. After the
[decoration planner](decoration.md) and placed biome check select this
feature, call `freeze.place(world, origin)`. The origin is an absolute
block position. The feature ignores its Y, consumes no random draws and
returns true even for a square with no writes.

## Live inputs

`FreezeWorld` extends `OreWorld` with a block light query. The default
returns zero for a fresh chunk before [initial lighting](light.md).
If block light is already available, supply actual values from 0 through
15. Provide the live motion-blocking [heightmap](heightmaps.md), the
block-resolution biome at that height, and readable states there and
immediately below. Include void air outside the build height.

The stock feature calls `setBlock` with flags 2. Apply writes immediately
in call order, even if the ID stays the same. No state written by this
feature has a [generic region post-processing target](postprocess.md).
A failed read or write aborts the feature. Discard the partial working
set on error.

## Placement order

Visit each X from the origin through X + 15, then each Z from the
origin through Z + 15 for that X. Look up the biome once at the first
available motion-blocking Y. Both tests use that biome. Evaluate its
[temperature](extensions.md) separately at the two block heights,
including altitude and the frozen-ocean modifier. Both tests require
a position inside −64 through 319, temperature below 0.15 and block
light below 10.

1. At Y − 1, replace source water with regular ice. Flowing water,
   waterlogged blocks and aquatic plants stay intact. This feature
   disables the water-edge test and can freeze an entire pond.
2. At Y, require a biome with precipitation and either air or existing
   snow layers. Recheck the support below after any ice replacement.
   The `cannot_support_snow_layer` tag excludes ice and barrier. The
   `support_override_snow_layer` tag permits honey block, soul sand and
   mud. Other supports require a full upward collision face as in the
   [spawn scan](spawn.md), or snow with eight layers.
3. Write one snow layer. Read the block below again and set its
   `snowy` property to true if present. This covers grass block, podzol
   and mycelium, including already snowy states.

## Independent checks

[FreezeVectors.java](../../test/vanilla/FreezeVectors.java) invokes the
stock `SnowAndFreezeFeature.place` method with a two-layer view of each
column. It checks the heightmap kind, biome query position, light channel
and write flags. The probe loads stock registries and tags. It supplies
no random source or generator to the feature.

[The Rust replay](../../versions/java-26-4/src/freeze/tests/replay.rs)
matched all 9,649 ordered writes over 82,432 columns. The synthetic
sweeps use every one of the 37,840 block states once in each position,
padding the final square with air. They hold the height fixed to reach
states that a natural surface would rarely present.

| Cases | 16 × 16 squares | Ice | Snow layer | Snowy property | Total writes |
|---|---:|---:|---:|---:|---:|
| All states below air | 148 | 1 | 8,160 | 6 | 8,167 |
| All states above grass | 148 | 0 | 59 | 59 | 118 |
| Altitude, light and build limits | 5 | 160 | 147 | 147 | 454 |
| Carved terrain | 21 | 335 | 573 | 2 | 910 |

For the last group Rust also regenerated the [carved terrain](terrain-probe.md)
and matched all 5,376 heights, surface biomes and pairs of input states
before replay. Seed 172, chunk (7, −8), froze 256 water blocks at
Y = 62. Seed 225, chunk (2, −4), froze none. These results also agree
with the two [stopped spawn trials](spawn.md). The terrain comparison
isolates this one feature with structures off and preceding decorations
omitted. It does not establish whole-pass parity.

## Reproduction

Use JDK 25, the stopped [pilot](testing.md) server libraries and a
[verified cache with reports](version-data.md) at `test/runs/data-dev/26.4`.
Run from the repository root with PowerShell 7. The local transcript
had SHA-256
`a67f1c1eb51cd7eb29cc0c87480ab9c380b92d2cce9b427d74f0d4f1ffeb66c0`.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/freeze-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/FreezeVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" FreezeVectors freeze.txt
    if ($LASTEXITCODE) { throw "Stock freeze placement failed" }
    Get-FileHash freeze.txt
} finally {
    Pop-Location
}
$env:CRABGEN_FREEZE_VECTORS = Join-Path $run.FullName freeze.txt
cargo test --release --locked -p crabgen-java-26-4 --lib freeze:: -j 3 -- --include-ignored --nocapture
```

Each case begins with its label and origin X, Z. Each of the next 256
rows gives Y, biome, the lower and upper state IDs and the two block
light levels. A write count follows, then absolute X, Y, Z and the new
state ID for each write.
