# Template placement and igloos in Java Edition 26.4

The [template reader](templates.md) preserves raw palette and block records. [Template placement](../../versions/java-26-4/src/template_blocks.rs) prepares them for live writes. Supported paths include stock Overworld igloos, sulfur spring templates, [shipwrecks and cold ocean ruins](marine-blocks.md) and [trial chambers](trial-blocks.md).

## Preparing templates

Call `Prepared::load(data, registry, id)` or `Prepared::load_many(data, registry, ids)`. The latter preserves input order and shares one immutable block catalog. Templates and the destination world must use the same registry. Missing resources return `Error::MissingTemplate`.

The provider precomputes all mirror and rotation combinations for each template state. To introduce a replacement state through a processor, call `bind` with that state before sharing the prepared template. Each palette has its own placement order. Fixed full collision cubes come first, then the remaining ordinary blocks, then blocks carrying NBT. Within each group the order is increasing Y, X, Z. `ordered(index)` exposes this sequence before transformation.

## Processing and writing

`Prepared::place` accepts a live `OreWorld`, `Settings`, the counted random stream, an ordered slice of mutable processors and an effect sink. A failure may leave earlier writes, effects and draws visible. Matching the random source matters even for a single palette.

1. `PaletteSource::Origin` seeds a local legacy generator from the translated origin. `PaletteSource::Decoration` draws directly from the caller's stream.
2. The per-block `Processor::process` hook sees the unchanged local input and the current block with transformed coordinates. A false result omits the block. Unless a processor requests `entire_piece()`, the initial clip excludes out-of-range inputs. Each `finish` hook receives the retained originals and mutable processed list before writes begin. The provided `Ignore` implementation accepts the named `minecraft:block_ignore` processor and returns `Error::Processor` for other names.
3. Apply the final clip, mirror and rotation. A block carrying NBT gets a temporary barrier followed by its actual state. The sink receives `BlockEntity` immediately, including any template container seed. The later `Changed` request follows shape reconciliation.
4. With waterlogging enabled, restore water to eligible spikes, stairs, slabs, fences, trapdoors and chests from the original source or neighboring sources. Water introduced by the template is excluded from neighbor sourcing.
5. Unless `known_shape` is set, visit exposed faces along each axis, then update each placed block in order. The sink receives explicit ticks and `Neighbors` notifications. Caller-owned scheduling handles duplicate suppression.
6. For supported template entities the sink receives a transformed anchor and payload with updated position and rotation and the original UUID removed.

`place_feature` is the processor-free spring entry point. The caller selects the resource, rotation and translated origin. This method uses the decoration stream for palette selection and enables waterlogging and shape updates.

For jigsaw pool pieces, bind a `JigsawReplacement` to each mutable prepared template once. It compiles stock final states with optional property assignments and discards connector metadata on replacement. Trial chambers filter structure blocks before replacement. [Villages and abandoned camps](settlement-blocks.md) use legacy elements, which filter structure blocks and air after connector replacement and the remaining processors.

## Igloo placement

Build `IglooBlocks::overworld(data, registry)` once per registry. At the igloo decoration slot call `place_with(world, target, start, progress, random, sink)` in reference order. The convenience method `place` collects effects. Keep one `igloo_blocks::Progress` per world and serialize each owner with `progress.apply(start)`.

Each segment samples the first-free `WorldSurfaceWg` height at its rotated reference column. Subtract 91 from that height to obtain the vertical offset for the original template position. The saved piece bounding box moves with terrain. The stored template coordinates stay unchanged. The basement chest marker consumes a separate loot seed after normal template placement. The top segment checks the block below its hatch even when the hatch lies outside the current target. Supply live neighboring reads and writes for both hatch and edge processing.

## Scope

The shape rules cover tested snow on grass, sulfur spikes, potent sulfur, water, lava, stairs, wooden fences, doors and gravity block cases. Additional blocks and surrounding materials can need other neighbor rules. Template entities support igloo residents and village and camp pool requests. Marine data markers emit loot and drowned requests separately. The caller owns block entity loading, entity insertion and persistence, loot application, tick scheduling and any later simulation. Other processor implementations, complete neighbor simulation, serialized entity parity and final decorated saves remain separate work.

## Reproduce the comparison

Use a local 26.4 server JAR, JDK and prepared data cache. Run from the repository root. The isolated Java probe initializes a game test world for stock entity constructors without entering a tick loop. Keep the world, extracted libraries and fixture local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/TemplateBlockVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/template-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) TemplateBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Template block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_TEMPLATE_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib template_blocks:: -- --include-ignored
```

The probe calls vanilla placement on a controlled level. The Rust test checks every state and coordinate write in order, explicit tick requests and delays, neighbor notifications, block entity accesses, the draw count and next long. The JVM also records write flags for diagnosis. The `OreWorld` interface exposes state and position, so the comparison excludes flags.

- The two seed 12345 igloos at chunks (1010, 1004) and (1011, 1029) use natural starts and carved terrain. A 5×5 grid of forced seed 0 starts exercises all rotations, cellar and no-cellar cases, and cross-chunk processing on controlled columns. Across 41 targets the comparison covers 8,171 writes, 128 surface samples, 8,070 neighbor notifications, 138 block entity accesses and 24 entity requests. It also checks the full saved start compound after every target, chest loot seeds, entity identifiers, fractional positions and yaw.
- All ten sulfur spring templates run in four orientations on stone, source water, air and mixed water, lava, stone and air. The 40 traces cover 43,858 writes, 43,564 neighbor notifications, 17,671 water tick requests and 1,812 lava tick requests.
- The fixed full collision classification used for placement order is checked against all 37,840 registry states.
