# Java Edition 26.4 Nether fortresses

The `fortress` module selects winners of the shared Nether complex structure set, builds fortress pieces and places them during decoration. Use it with the matching `nether::Terrain` and [prepared data cache](version-data.md).

## Selection and layout

Bind `Complexes::new(data, &terrain)?` once per seed. `spread()` exposes the shared random-spread rule with spacing 27, separation 4 and salt 30084232. `select(chunk)?` returns `None` outside the grid and `Some(Kind::Fortress)` or `Some(Kind::Bastion)` at each winner.

The structure set weights fortress and bastion 2 to 3. A bastion attempt draws its rotation and first template from a fresh large-feature stream. The biome check samples the horizontal midpoint of its rotated bounds at height 33, using Java's midpoint rounding toward zero before conversion to quart coordinates. Basalt deltas reject that attempt and the set retries with a fortress. Sampling just the chunk center can change which structure wins.

`generate(chunk)?` returns immutable fortress starts only. The layout grows a randomly ordered frontier of children from the entrance crossing. It tracks separate bridge and castle quotas, consecutive-piece restrictions, collisions, depth and distance limits, and random seeds for broken bridge ends. A final vertical shift places the assembly relative to the 48–70 height range.

For an isolated target, use `nearby(chunk)?` to gather all fortress owners within eight chunks on each axis. For a batch, cache `generate` by owner and retain that same halo around every target. Keep the starts in owner X then Z order. [Structure references](pieces.md) use the intersecting starts.

## Placement and saving

Bind `FortressBlocks::new(data, terrain.blocks())?` and one mutable `Progress::default()` per world. Pass the current slot's random stream through all intersecting starts. The built-in adapter for `nether_features::Features::decorate_rows_with` looks like this.

```rust
|world, _, entry, random| {
    if entry.id == "minecraft:fortress" {
        blocks.place_linked(world, &starts, &mut progress, random).map(Some)
    } else {
        Ok(None)
    }
}
```

For a custom `OreWorld`, call `place_with(world, chunk, start, progress, random, sink)` per linked fortress. It clips writes to the target's 16×16 columns in Y 1–255. Supports can extend down to Y 2. The sink receives the mutable world and an ordered `Effect` for each shape mark, zero-delay lava tick request, loot chest or blaze spawner. The lava entrance can request the same tick twice. Let the tick queue handle duplicates. Chests use `minecraft:chests/nether_bridge` with the supplied signed loot seed. Discard the affected working set if placement fails.

Finish placement in all contributing targets before writing an owner's final flags. A corridor's `Chest` flag clears on placement and a throne's `Mob` flag becomes true. `progress.apply(start)` returns the updated single owner tag. `progress.saved_tag(chunk, &starts)?` builds a complete `structures` compound and updates the local fortress while preserving other families' original tags.

## Reproducing the stock comparison

Run from the repository root with a compatible JDK and local vanilla 26.4 server JAR. The probe uses stock registries, templates, structure selection, reference generation and clipped placement on a controlled world. It runs without game ticks. Keep generated data in the ignored run directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/FortressVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/fortress-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) FortressVectors refs.nbt
    if ($LASTEXITCODE -ne 0) { throw "Fortress probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_FORTRESS = Join-Path $run.FullName refs.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib fortress:: -- --include-ignored
```

The comparison samples an 8×8 spread grid at grid indices −4 through 3 for each of seeds 12345 and 0. All 128 winners matched, including 64 fortresses with 7,548 children covering all fourteen piece kinds. The fixture includes 1,600 calls to `ChunkGenerator.createReferences` at offsets −8, −4, 0, 4 and 8 on each axis. Only the sampled fortress winners contribute to that reference pass.

The first six fortress winners per seed also run through every target in their bounding rectangles. Inputs vary between netherrack, air, lava and glow lichen. Blocks reset for each target and piece flags persist across the traversal. The comparison matched 1,784 clipped passes, 1,056,356 ordered writes, 15,278 marks, 50 loot chest requests with seeds, 24 blaze spawners and 24 lava tick requests. It checks 100 counted random draws, each pass's next random long and the resulting piece flags. These fixtures isolate the fortress algorithm. Other structures, later biome decoration, save persistence and tick execution need separate checks.

The Rust integration test also places linked pieces during Nether decoration for seed 12345 at chunks (−95, −89) and (−95, −85). It checks the surviving blaze spawner and chest metadata on generated terrain.
