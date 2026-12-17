# Java 26.4 Overworld fossils

[`Fossils::overworld`](../../versions/java-26-4/src/fossils.rs) loads the
eight pairs of bone and ore templates once per registry. The lower
placement targets `minecraft:fossil_diamonds`, the upper one
`minecraft:fossil_coal`. The caller runs the outer placement modifiers.
Call `place_with` on the configured ID and absolute position using the
same counted decoration stream. Handle the emitted template effects in
order, including fluid and block ticks requested by neighbors. Keep the
current world available for both reads and writes.

## Placement

1. Draw a rotation and a pair index. Center the rotated footprint on the
   feature's X and Z. Query `OCEAN_FLOOR_WG` in X then Z order and cap
   the result by the input Y.
2. Move 15 to 24 blocks below that height and clamp to Y −54. Inspect the
   eight bounding box corners. More than four air, water or lava corners
   reject placement after three draws.
3. Place the bone template with 90% integrity. Then place the overlay
   with 10% integrity, replacing the overlay ore with deepslate diamond
   ore for the lower placement. Check the live
   `features_cannot_replace` tag after each rot decision. A valid site
   still returns success when every candidate is protected.

Both templates have a single palette and no entity payloads. The loader
checks those assumptions and validates template dimensions, materials,
processor order and tag selection. Each pass explicitly consumes its
palette draw and one float per input block before applying its ordered
mask through the template engine. Every stock template fits inside the
three-chunk placement clip. The two input lists can differ in length.

## Stock comparison

Use the [prepared cache](version-data.md) and JDK. Run from the checkout
root. The [probe](../../test/vanilla/FossilVectors.java) constructs a
game test level in a new ignored directory without entering the tick loop.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/FossilVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/fossils-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) FossilVectors fossils.nbt
    if ($LASTEXITCODE -ne 0) { throw "Fossil probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_FOSSILS = Join-Path $run.FullName fossils.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- fossils:: --include-ignored
```

The fixture contains 256 calls per configured ID. Of those, 32 per ID
use carved normal Overworld terrain near chunk (−1184976, 970253)
at seed 12345. The rest cover air, stone, lava, water, protected blocks,
and mixed foundations. These are forced configured placements. They
bypass the outer rarity, biome and height selection and do not include
earlier feature writes.

All 512 calls matched including 320 successful placements and 192
rejections. The 64 terrain calls included 63 successes. All 56 bedrock
controls were accepted with zero writes. The comparison checked 26442
height queries, 17308 writes, 17308 neighbor notifications, 15165 block
tick requests and 6137 water tick requests. It also checked the return
value, draw count and next random word for every call.
