# Java 26.4 Nether terrain

[`nether::Terrain::new(&data, seed)`](../../versions/java-26-4/src/nether.rs)
loads the stock profile, block report, climate table, material rules and
cave settings from a [verified cache](version-data.md). Share a terrain
source within a world. Give each worker its own `terrain.worker()` to
reuse the density buffer and biome cache without sharing mutable state.

- `worker.generate_terrain([cx, cz])` generates a chunk before features,
  structure block placement, lighting and simulation.
- `worker.noise_section([cx, sy, cz])` returns the 64 original quart
  biomes in a section. Valid section indices run from 0 through 15.
- `worker.with_structures(position, &input)` accepts preselected
  [structure density influences](beardifier.md). The caller handles
  structure layout and selection.
- Resolve a state with `terrain.blocks().state(id)` and a biome with
  `terrain.biomes().name(id)`. Biome IDs are local to this dimension.

The chunk carries 65,536 blocks, zoomed biomes and post-processing flags.
All arrays use local index `x + 16 * z + 256 * y`. The first Y is
`terrain.min_y()` at zero. Terrain only fills Y 0 through 127. Biomes
also cover the air above the roof through Y 255.

## Sampling order

The base noise starts from the signed world seed. Two vertical gradients
and a scale are applied to a 5 by 17 by 5 lattice. Linear interpolation
uses cells four blocks wide, eight high and four deep. The sampler adds
structure density after the squeeze.

Temperature and vegetation use the legacy Nether octave algorithm with
the seed and its wrapping successor respectively. Both are horizontal
fields. The climate resolver still processes repeated vertical samples
in section, X, Y, Z order to preserve tie behavior. Each worker caches
102 source chunks, enough for one region row, adjacent rows and edges.
Block-resolution zoom reads adjoining quart values and clips vertical
samples at the dimension limits. It does not require neighboring terrain.

Surface rules read seven named noise fields per horizontal column.
Bedrock gradients use separate named positional streams. Floor and
ceiling depths describe the original density field. The
[cave mask](carvers.md) uses a single Nether cave definition for all
five biomes. Constant radius and floor providers consume no random draws.
The mask clips to Y 2 through 120 and respects bedrock. Empty spaces
below Y 32 fill with lava. Lava from a surface rule carries a
post-processing flag. Ordinary sea lava needs no update.

## Reproducing the comparison

Run the [Nether probe](../../test/vanilla/NetherVectors.java) from the
checkout root with the local 26.4 server JAR and a matching JDK. The probe
shares the tag loader, biome preparation and carving entry point with
[TerrainVectors](../../test/vanilla/TerrainVectors.java). It uses game
classes directly with in-memory chunks, no existing world and no ticks.
Keep the JAR, extracted libraries and generated NBT in ignored paths.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/NetherVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/nether-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherVectors nether.nbt
    if ($LASTEXITCODE -ne 0) { throw "Nether probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NETHER = Join-Path $run.FullName nether.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- nether:: --include-ignored
```

The comparison covers 100 cases across seeds 0, 12345, -17 and both
signed 64-bit limits. Each seed has a three-by-three square around the
origin, ten distant or boundary cases and an additional origin case with
a synthetic rigid box. Two positions selected on seed zero exercise the
rare wart blocks of both forest biomes.

| Field | Entries compared | Differences |
| --- | ---: | ---: |
| Temperature, vegetation and seven surface noise fields, raw float bits | 230,400 | 0 |
| Surface depths | 25,600 | 0 |
| Final densities, raw float bits | 3,276,800 | 0 |
| Cave mask bits | 3,276,800 | 0 |
| Quart biome IDs | 102,400 | 0 |
| Zoomed biome IDs | 6,553,600 | 0 |
| Block states and post-processing flags | 6,553,600 | 0 |

The sample includes all five biomes, 275,731 set cave bits and 113
post-processing positions. A separate Rust test evicts the entire
neighborhood from the worker's biome cache and verifies regeneration with
an empty influence set. The shared carver change also passed the 1,120
[Overworld mask controls](carvers.md). These checks cover pre-decoration
terrain. Nether structure starts, generated features, lighting and saved
world loading need their own comparisons.
