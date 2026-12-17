# Java 26.4 Nether fossils and ruined portals

Construct [`NetherRuins::new(&data, &terrain)`](../../versions/java-26-4/src/nether_ruins.rs)
with the same [Nether terrain source](nether.md) used to build your chunks.
Queries take absolute X and Z chunk coordinates.

1. Cache the vector from `generate(owner)` once per potential owner.
   Both placement sets can accept the same chunk. For single-target
   checks, `nearby(target)` gathers accepted starts in the eight-chunk
   halo by visiting intersecting spread cells.
2. Use [`pieces::structures`](pieces.md) for starts and reference tags.
   For terrain generation include the ordered rigid boxes from
   `nether_ruins::influences(target, starts)` in the chunk's beardifier.
   A fossil's reference box extends twelve blocks beyond the piece.
   The density kernel uses the actual piece bounds with `beard_thin`
   and zero ground offset. Portals contribute no density.
3. During [Nether decoration](nether-features.md), call
   `place_linked(window, id, starts, random)` for the structure slots
   `nether_ruins::PORTAL` and `nether_ruins::FOSSIL`. Supply the slot's
   seeded stream and the same owner starts. A positive return means the
   slot has a linked start, including links that produce no writes.
   Neither structure changes its piece tag on placement.

## Placement behavior

Fossils require soul sand valley at the sampled location. Height sampling
resolves the profile's upper anchor against 128 generated blocks in the
256-block dimension. The search descends the raw noise column, stopping
at solid ground with an empty block above and rejecting Y at or below
sea level. On every chunk intersecting the piece the stock implementation
expands the clip and places the whole fossil. A positional stream seeded
at the center of the piece makes the dried ghast decision and selects
its base position and facing.

The Nether portal uses the shared ruined portal geometry, its own
four-corner height search, and a single setup with no air pocket.
The chunk containing the template center places the whole portal.
The Java 26.4 blackstone replacements run after aging and lava
substitution. Surrounding netherrack and magma can replace lava.
Chests retain their loot table and seed. Fast lava requests ten ticks
and falling gravel requests two. The destination protochunk keeps the
first tick per position and type with saved delay zero.

## Stock comparison

[NetherRuinsVectors.java](../../test/vanilla/NetherRuinsVectors.java)
uses a private game test server to bootstrap the normal registries.
It samples stock starts and calls the stock placement method against a
recording region backed by fresh Java terrain. It never enters the
server tick loop. The terrain includes the tested fossil influence
where applicable. Each case isolates one structure, excluding unrelated
features, nearby structures and later gameplay changes.

Run from the checkout root with JDK 25 and the
[prepared 26.4 cache](version-data.md). Keep the JAR, extracted classes,
trial data and NBT results local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/NetherRuinsVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/nether-ruins-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) NetherRuinsVectors ruins1.nbt
    if ($LASTEXITCODE -ne 0) { throw "Ruins probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NETHER_RUINS = Join-Path $run.FullName ruins1.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- nether_ruins:: --include-ignored --test-threads=1
```

Seeds 0 and 12345 covered 2,304 candidates. Both implementations
accepted 109 fossils and 1,152 portals with identical full start tags
and bounds. One start per template per seed covered all fourteen fossils
and thirteen portal shapes, across 238 target chunk visits. The Rust
checks matched all 27,589 sampled initial terrain states, 47,399 draws,
the next random word after each visit and 22 final chest payloads.
All 36,266 events matched in order within the 3×3 window.

| Recorded event | Count |
| --- | ---: |
| Block writes including eight dried ghast writes | 24,580 |
| Neighbor callbacks | 6,554 |
| Post-processing marks | 1,560 |
| Lava tick requests before deduplication | 3,554 |
| Gravel tick requests before deduplication | 18 |

The Overworld portal regression also matched 45 starts and 70 placement
visits through the shared geometry and materials code. These isolated
checks establish the observed structure behavior. Cross-structure
interactions need a full decoration replay.
