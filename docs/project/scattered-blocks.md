# Java 26.4 scattered structures

[`ScatteredBlocks`](../../versions/java-26-4/src/scattered_blocks.rs) accepts
a referenced [piece layout](pieces.md), a live `ScatteredWorld`, the target
chunk and the slot's current counted decoration stream. Bind it with
`ScatteredBlocks::overworld(&data, &blocks, seed)`. Keep a single
`scattered_blocks::Progress` per world in decoration order. Each call
to `place_with` updates the affected piece's saved state. Use
`progress.apply(&start)` when assembling the owner's structure data.
`ScatteredWorld` extends `OreWorld` with a mutable `region_random()` source.
Earlier writes affect later reads. Abort the trial on an error.

## Buried treasure

Start at the frozen `OCEAN_FLOOR_WG` height at the piece's X and Z,
then search down to one above the world floor. Stop above the first
sandstone, stone, andesite, granite or diorite. Repair air, water and lava
neighbors in direction order. An unsupported horizontal gap uses the
foundation material. Otherwise the cover is the current block, or sand
for an open center. Update the piece's single-block box even if a chest
already occupies the site.

A fresh chest faces away from a single solid neighbor. Multiple solid
sides cause a north, south, west, east fallback. The first encountered
adjacent chest keeps the default facing if inspection reaches it before a
second solid neighbor. Only a new chest consumes a loot seed. Forward
`Effect::Template` to the ordinary template effect handler.

## Swamp huts

The first target samples the mean motion-blocking height without leaves
inside the clip. Store the height and shifted piece bounds. The frame
handles the four orientations, including the mirrored stair corners.
Support pillars descend through air, liquids, glow lichen and seagrass.
Forward each `Effect::Mark` to the post-processing queue for the owning
chunk. The four oak fences need explicit shape checks in addition to any
automatic marks from block writes.

When `Effect::Witch` and `Effect::Cat` fire, respectively call
`HutMob::witch` and `HutMob::cat` on the live region random source and
preserve insertion order. The witch consumes three words, the cat
another five. The structure tag selects the all-black variant and the
next draw chooses between classic and royal sound. Use the returned
mob's `id()` for UUID generation and
[`Entity::hut`](../../crates/crabgen-app/src/save/entities/hut.rs) to build the persistent
resident. Separate piece flags prevent duplicate spawns.

## Desert pyramids

The first target uses the lowest motion-blocking height without leaves
across the whole 21 by 21 footprint, including neighboring chunks. Each
target consumes a vertical offset draw even after the piece has moved.
Save the unshifted height in `HPos` and apply the draw to `BB` only on
alignment. The vault's four flags track chests in south, west, north,
east order. Placement visits north, east, south, west.

The cellar uses one region boolean and 25 region floats per target.
Two separate world-seeded legacy positional streams select a collapsed
roof site and shuffle the 83 underground sand positions. All targets
share the same positions, so reconstruct the set in world Y, Z, X order
before every shuffle. Choose five to seven underground brushable blocks
and the extra roof site. Only write inside the current clip. The loot
seed is the packed absolute block position. Forward these assignments
through `Effect::Template` to the brushable block payload handler.

## Jungle temples

Align to the mean sampled ground as for a hut. Each weathered stone
position consumes a float before any air carving. The staircase, two
tripwire circuits and lever puzzle use oriented states. Each trap
assigns a stocked dispenser and each chest uses the shared chest facing
logic. Forward `Effect::Template` for both. Four flags on the piece
track successful placements. This stage sets initial redstone states
without running neighbor simulation.

## Desert well

This is a configured feature. The stock placement checks rarity, the
surface, a two-layer foundation and biome eligibility before entering
the `minecraft:desert_well` overlay. Use the [branch graph](branches.md)
for the three nested offsets. Route terminals accepted by
`ScatteredBlocks::supports_well` to `desert_well_with`. Pass the inline ID,
the terminal position, the same decoration stream and an effect sink.
Do not center the origin a second time.

The first terminal places the well. Two independent offset selections
choose the buried sand positions at depths one and two. Each template
consumes a singleton weight draw, a rotation and a single palette draw.
The overlay therefore consumes 11 counted draws. Each buried sand
processor appends the archaeology loot table and uses a positional
legacy random source for the seed. Forward the block entity, changed,
neighbor, block tick and fluid tick requests through the same template
handler as other structures.

## Reproduction

Use the [pinned 26.4 cache with reports](version-data.md) and a JDK.
Run the probe under a new ignored directory from the checkout root.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/ScatteredBlockVectors.java).Path
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/scattered-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $terrain $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) ScatteredBlockVectors scattered.nbt
    if ($LASTEXITCODE -ne 0) { throw "Structure probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SCATTERED = Join-Path $run.FullName scattered.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- scattered_blocks:: --include-ignored
cargo test --locked -p crabgen-app --lib -j 3 -- save::entities::hut:: --include-ignored
```

[ScatteredBlockVectors](../../test/vanilla/ScatteredBlockVectors.java)
uses the stock game test level without entering its tick loop. It records
actual terrain reads on freshly carved chunks for natural placements.
Controlled trials override the terrain to expose specific branches.
Rust reconstructs the start and decoration stream and compares the
ordered height requests, state writes and effect positions, saved block
entities, piece progress, draw counts and the following random long.
These checks isolate structures from earlier feature writes.

For seed 0, natural treasure starts in chunks (0, −22) and (15, −22)
moved from Y 90 to 59 and 57. Both matched. Another 23 controlled trials
matched across all 16 horizontal obstruction masks, all five foundation
types, unsupported gaps, preexisting chests and a failed search. The 25
placements saved 23 loot chests and three empty chest neighbors. The
latter are a consequence of using an existing chest state as cover.
Copies receive empty inventories.

For seed 12345, natural swamp huts at (−824433, −989290) and
(1182317, −1220139) plus 16 controlled trials covered all four
orientations. All 18 matched including four explicit marks per hut.
The probe installs the actual hut start and reference in the game test
level so that the cat can query its structure. It uses a controlled
region seed of `31 * chunkX + chunkZ` to isolate the spawn-time draws.
All 36 reloaded resident records matched using the reference UUIDs,
including 11 royal and seven classic cats. The following region random
word also matched.

Both pyramid types were checked at two natural starts each with seed
12345, along with 11 forced starts per type covering all orientations.
The controls use the stock piece constructors directly to bypass the
sea-level check on synthetic foundations.

| Structure | Natural starts | Target clips | Ordered events | Final block entities |
| --- | --- | ---: | ---: | --- |
| Desert pyramid | (−1184976, 970253), (−635344, −652274) | 52 | 107576 | 52 chests, 96 brushable sand blocks |
| Jungle temple | (1545605, 665892), (−1310254, 1506377) | 13 | 32318 | 26 chests, 26 dispensers |

All events, saved piece tags, block entity payloads, decoration counters
and subsequent words from both streams matched. Each jungle temple
consumed 1530 counted draws. Results cover first placement in X then Z
target order. Other targets may arrive first during normal decoration,
and earlier features can change terrain heights and foundation reads.

For the [desert well probe](../../test/vanilla/DesertWellVectors.java)
reuse the extracted dependencies and environment above.

```powershell
$well = (Resolve-Path test/vanilla/DesertWellVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $well
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) DesertWellVectors wells.nbt
    if ($LASTEXITCODE -ne 0) { throw "Well probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_WELLS = Join-Path $run.FullName wells.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- scattered_blocks::well:: --include-ignored
```

The stock configured feature matched the Rust graph for 48 dry and
16 submerged controls. Checks covered 8576 writes, 8256 neighbor updates,
5072 water tick requests, 9124 block tick requests, all 128 brushable
block entity records, the draw count and the following random word.
This test enters the overlay directly and bypasses the outer placement
filters, including the one-in-1000 rarity check.
