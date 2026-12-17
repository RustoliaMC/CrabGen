# Default Superflat in Java Edition 26.4

CrabGen's `flat` provider targets the Overworld of the `minecraft:flat` world preset. This choice matters for structures. The separate layer preset `minecraft:classic_flat` has only villages, while the world preset has both strongholds and villages. Custom layers, biome overrides, the all-dimensions flat preset and custom structure sets are outside this provider.

## Terrain and generation settings

Build `Flat::overworld(data, blocks, biomes)?` once from the shared [cache](version-data.md) and the Overworld registry tables. The provider validates the preset and looks up the plains ID once. `generate_terrain([chunk_x, chunk_z])?` produces an ordinary `terrain::Chunk` in X, Z, Y storage order. Every block and quart has biome `minecraft:plains`. `block(y)` queries the corresponding column and returns `None` beyond the dimension's build height.

| Absolute Y | Block |
| --- | --- |
| −64 | Bedrock |
| −63 through −62 | Dirt |
| −61 | Grass block |
| −60 through 319 | Air |

The first free Y is −60 for all heightmaps before structures. The generator reports a spawn height of −60 and a sea level of −63. No block requests postprocessing in the base pass. Skip density sampling, structure terrain adjustment, carvers, surface rules, biome features, lakes and original mob population. Structure block placement can still change heightmaps, queue updates and create entities.

For fresh save metadata use `flat::generator()` as the compound at `data.dimensions.minecraft:overworld.generator`. Keep the outer dimension type `minecraft:overworld`, the world seed, global structure toggle, Nether and End settings independent. The vanilla generator codec includes explicit byte zeros for `features` and `lakes`, a fixed biome, typed layer compounds and an ordered structure override list. `flat::matches_generator(&compound)` accepts this exact typed form and rejects alternate settings. The world-level `generate_structures` flag controls whether the structure pass runs. It does not remove the override list from saved generator settings.

## Structure integration

For tiled generation create `terrain::Terrain::overworld(data, seed)?` for the shared seed and registry tables, then bind `Flat::overworld(data, terrain.blocks(), terrain.biomes())?` for the actual blocks. Use `neighborhood::Features::superflat(data, &terrain)?` to prepare each generated flat chunk. The prepared chunks still answer biome queries with plains, but contribute no biome feature slots.

With structures enabled, create `structures::Structures::superflat(data, &terrain, &placements)?` and request a bounded `tile(min, max)?`. The tile includes the eight-chunk reference halo automatically. Its density contribution is empty. Build `StructurePass::new(data, &terrain, &tile)?` and call both `with_strongholds` and `with_templates` on it. Reuse the pass through `Features::row_with_structures` and serialize `pass.saved_tag(owner)?` after all dependent centers finish. Without structures the flat row pass has no slots. Keep the flat and noise-based feature providers, tiles and prepared chunks separate.

For direct layout queries use `flat::Structures::overworld(data, registry, seed, biomes, placements)?` and `in_chunk([x, z])?`. For manual scheduling, supply an empty contributing biome list to `Decoration::plan` with the structure flag enabled. Passing plains as a contributing biome would incorrectly schedule ordinary plains vegetation and ores.

- `positions()` yields all 128 stronghold owners in ring order. The ring generator always uses seed zero. Each preferred-biome search picks independent block offsets in −112 through 112 around the chunk center and converts to chunk coordinates with floor division. The actual piece layout still uses the world seed.
- Strongholds use the flat generator's minimum Y of zero for vertical placement. The dimension starts at −64. With sea level −63 the lowest piece starts at Y 2, well above the terrain. Most [stronghold shells](stronghold-blocks.md) skip air. Keep the output of each room's own selector and clipping rules.
- Village candidates retain the seeded spread grid and weighted selection. Only plains villages pass the fixed biome checks. The start and terrain-matching attachments use a constant first free height of −60. Retain the normal dimension bounds for piece collisions.

## Reproducing the stock comparison

Run from the repository root with a local Java Edition 26.4 server JAR, compatible JDK and prepared data cache. The probe loads the registered world preset and serializes its generator through the stock codec. It builds terrain in memory and generates actual structure starts without starting a server or running gameplay ticks.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/FlatVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/flat-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) FlatVectors flat.nbt
    if ($LASTEXITCODE -ne 0) { throw "Flat probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_FLAT = Join-Path $run.FullName flat.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib flat:: -- --include-ignored
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib neighborhood::flat_tests:: -- --include-ignored
```

For each of seeds 0 and 12345 the probe checks chunks (0, 0), (−1, −17) and (1874999, −1875000). Java verifies uniform states and biomes across each layer before recording compact vectors. The Rust comparison checks 589,824 blocks, all heightmap types, postprocessing, metadata, 256 ring entries, eight stronghold starts and sixteen village starts. It compares adjusted bounds and full start tags for 1,320 stronghold pieces and 1,685 village pieces. These vectors end before structure block placement and save publication.

The second test uses the data cache alone. It checks that the neighborhood pass leaves base terrain intact without structures and schedules only structure slots when linked starts are available. It covers the seed-zero plains village owned by (15, 2) and a portal spawner in (−23, −108) linked to the stronghold owned by (−19, −108), including the saved spawner flag.
