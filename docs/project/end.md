# Java 26.4 End terrain

[`end::Terrain::new(&data, seed)`](../../versions/java-26-4/src/end.rs)
validates the normal End profile and its five biomes against a prepared
cache. Share one terrain source per world. Each `worker()` has private,
bounded scratch and can process chunks in any order.

* `worker.generate_terrain([chunk_x, chunk_z])` returns the fresh End
  terrain and saved block biomes before decoration.
* `worker.noise_section([chunk_x, section_y, chunk_z])` returns 64
  unzoomed quart biome IDs for sections 0 to 15.
* `worker.with_structures(position, &beardifier)` applies supplied
  [structure density inputs](beardifier.md) after the density squeeze.
  Structure selection and block placement remain the caller's tasks.
* `terrain.blocks()` resolves state IDs. Use
  `terrain.biomes().name(id)` for persistent biome names. End IDs are
  local to this provider.

The arrays use X, then Z, then Y order. The first layer is
`terrain.min_y()` at zero. All 256 layers carry biomes. Density is
sampled only for Y 0 to 127. End stone fills positive density, air fills
the rest. The End has no carvers or aquifer updates. This stage produces
no light, structure blocks, gateways, spikes or decoration features.

## Seed and distance

The base octave stacks and outer island simplex lattice start from
independent legacy streams seeded by the signed world seed. The island
source skips 17292 draws before constructing its permutation. Candidate
sites must be outside the 64-chunk radius and pass the simplex cutoff.
The radius uses 64-bit squares. The slope uses Java float arithmetic
even near the world border.

A worker caches candidate sites in a 32 by 32 table keyed by absolute
chunk coordinate. It evaluates the sites once per neighborhood and
combines their radial heights at the nine terrain sample positions and
nine biome centers. The central island uses block distance from the
origin. Beyond the central biome radius, the erosion at the chunk
center selects highlands, midlands, barrens or small islands. The raw
biome is constant within each chunk. Block-resolution zoom still needs
neighboring chunk IDs and the vertical coordinate of each block.

Terrain combines the island field and blended noise at 297 vertices.
Two vertical gradients, the density scale and 8 by 4 by 8 linear
interpolation follow the stock volume evaluation order. Workers reuse
each vertical interpolation step for its four blocks.

## Stock comparison

Use [the local 26.4 cache with reports](version-data.md). The
[probe](../../test/vanilla/EndVectors.java) runs stock in-memory biome,
noise and material generation without server startup or existing saves.
Run from the checkout root.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/EndVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/end-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) EndVectors end.nbt
    if ($LASTEXITCODE -ne 0) { throw "End probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_END = Join-Path $run.FullName end.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- end:: --include-ignored
```

The fixture samples 32 locations for each of six signed seeds, including
both signed limits. It covers the central island, the transition at
radius 64, empty terrain, mixed biome edges and positions near the
world border. Six additional trials at (64, 1) inject a synthetic rigid
box through the game's structure sampler context.

All 198 chunks matched, including 1782 island samples, all 6488064
final density floats compared by raw bits, 202752 quart biome entries,
12976128 block states and their zoomed biome IDs. All five End biomes
occurred. At 338178 block positions the zoom selected a different
biome from the chunk's own quart source. No post-processing entries
were present. The probe bypasses carvers. The Rust loader verifies
that the stock End biome definitions have empty carver lists.
