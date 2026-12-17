# Java Edition 26.4 ocean monument placement

[Piece generation](pieces.md) saves one `minecraft:omb` building for a monument. Its interior is reconstructed at placement. The [Rust placer](../../versions/java-26-4/src/monument_blocks.rs) reads the generated start, stock registry and live target blocks.

## Calling the placer

Build `MonumentBlocks::overworld(data, blocks, seed)` once per world. Use the seed that generated the starts. At the `minecraft:monument` structure decoration slot, pass the same counted stream through all linked starts in their reference order.

- `place(world, target, start, random)` writes directly through `OreWorld` and returns a vector of ordered effects.
- `place_with(world, target, start, random, sink)` lets the caller handle each effect immediately, between block writes. An error stops placement without rollback.
- `WaterTick(at)` requests a source water tick with delay zero. The caller handles scheduling and duplicate suppression.
- `ElderGuardian(at)` requests an elder guardian at the supplied block's Y and horizontal center. Constructing, finalizing and saving an entity are separate operations.

There is no persistent per-room progress. Each target's reads include earlier writes. Different targets can share the immutable provider.

## Layout and placement

An owner-seeded legacy stream consumes the orientation draw, then selects a core, shuffles 46 cells and prunes openings while preserving connectivity to the entrance. The exterior connections remain open. Fitting reserves cells for the vault, entrance and larger rooms before filling remaining space with individual rooms. Two opposite wing designs and a penthouse complete the plan. Building-local bounds are transformed using the saved orientation.

The target's decoration stream supplies the center-pillar and wet sponge choices. Room bounds control which rooms consume draws. The placer clips write ranges in local coordinates and preserves Y, X, Z write order, including repeated writes. It uses separate predicates for the water-clearing pass, source-water ceilings and support columns.

## Reproduce the comparison

Run from the repository root with a local 26.4 server JAR, JDK and prepared data cache. The standalone JVM initializes a game test world in the ignored run directory for the entity constructors. It never enters the server tick loop. Keep the extracted libraries, temporary world and fixture local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MonumentBlockVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/monument-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) MonumentBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Monument block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MONUMENT_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib monument_blocks:: -- --include-ignored
```

The probe calls vanilla's structure set, reloads the resulting start, inspects the reconstructed room tags and runs stock `StructureStart.placeInChunk` with vanilla's writable area. A controlled level records successful block writes, water tick requests and guardian insertions in a single sequence. Guardian position and full health are checked at insertion. The separate world random stream used in entity finalization is outside the comparison.

Seed 12345 covers the two natural monuments at chunks (1037, 1014) and (1036, 1037) near the pilot, with actual carved terrain from the isolated terrain probe. Nine natural seed 0 starts cover stone, water over a stone floor, mixed ice and liquids, and empty space. The last start at (−380, −113) exercises the rare two-storey room spanning two cells along Z.

The 11 starts span all four orientations and all 11 room types. Rust independently regenerates 329 ordered room bounds and replays 176 targets. The comparison covers 940,215 writes, 627,632 water tick requests, 33 guardian requests, 2,563 counted decoration draws and the next long for each target. These are isolated placement results. Other structures, downstream fluid simulation, entity NBT and full decorated saves remain outside this check.
