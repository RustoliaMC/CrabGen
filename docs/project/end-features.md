# Java 26.4 End decoration

Build [`end_features::Features`](../../versions/java-26-4/src/end_features.rs)
once with the [normal End terrain](end.md) source, matching prepared data
and a structure switch. For each fresh unmodified `end::Chunk` from
that same source, call `prepare`. Keep the resulting `DecorationChunk`
until all neighboring centers have had a chance to write it.

Use `decorate_rows(&mut chunks, width)` for an entire rectangle in X-fast
order, or `decorate_row(&mut chunks)` for a three-row strip. The first and
last rows and columns supply a terrain halo. On the next strip retain the
last two prepared rows and append one fresh terrain row to the south.
Every interior center is visited once from west to east, then north to
south. For a rectangle of final chunks, run the surrounding ring of centers
as well, requiring two extra terrain chunks on each side.

The trace contains one ordered list of slots per center. Feature indices
come from the normal End biome order. The selected subset is the union of
the nine block-biome palettes, with a second biome check at each candidate.
Structure indices still use the global registry.

| Step | Index | Placement |
| --- | --- | --- |
| 0 | 0 | Occasional islands in the small End islands biome |
| 4, structures | 20 | [End city pieces](end-city-blocks.md) with optional ship and residents |
| 4, features | 0 | Return gateways above live motion-blocking heights |
| 4, features | 1 | Central island spikes and crystals |
| 9 | 0 | Chorus plants on End stone |
| 10 | 0 | Arrival platform at the fixed End placement |

A spike is owned by the center of its column. Its circular shaft and
occasional cage can cross into another chunk. The world seed selects a
permutation of ten sizes. The individual placement stream controls crystal
yaw. Only the two guarded ranks have iron bars. The west spike is centered
at (-42, -1), accounting for the floor of a tiny negative sine.

Gateways contain an exact exit at (100, 50, 0), an age of zero and full
block entity metadata. The platform feature uses (100, 49, 0) as its
placement origin, laying obsidian one block lower and clearing three
layers above the floor. The separate void-start platform belongs to
`minecraft:the_void`, outside the five normal End biomes. Dragon-fight
initialization, later portal activity, entity AI and ticks are outside
this pre-tick pass.

After the sweep, read `terrain()`, `live()`, `structures()`,
`block_entities()`, `postprocessing()` and `entities()` on completed
chunks. Use each request's `id()` and `at()` for a stable End UUID.
The corresponding entity constructors are `Entity::end_crystal`,
`Entity::shulker` and `Entity::elytra`. Shulker yaw is private to the
stock entity, while the generated crystal angle is seed-reproducible.
A failed pass leaves earlier writes in the neighborhood, so discard the
affected buffers before retrying.

## Reproducing the stock comparison

Use the [prepared cache](version-data.md) and the pinned 26.4 server.
Run the following from the checkout root. The Java probe loads a game
test server without ticking. It places stock features and cities through
a level proxy over freshly generated End terrain.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/EndFeatureVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/end-features-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) EndFeatureVectors features.nbt
    if ($LASTEXITCODE -ne 0) { throw "End feature probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_END_FEATURES = Join-Path $run.FullName features.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- end_features:: --include-ignored
cargo test --locked -p crabgen-app --lib -j 3 -- save::entities::end_crystal:: --include-ignored
```

The comparison for seeds 0 and 12345 includes the central spikes,
arrival platform, outer islands, naturally selected return gateways
and two partially overlapping city neighborhoods with structures enabled.
The probe finds its rare samples using the real slot index, rarity draw
and noise biome. It does not force a successful placement.

The ten squares covered 202 centers and 410 chunks including the halo.
All 26,869,760 final block states, 1,640 packed heightmaps, 22 block
entity compounds and 466 slot traces matched. The traces include the
success flags, 2,815 counted draws and the next random word. The city
samples compared start tags and reference arrays. The stock probe found
no pending post-processing or scheduled ticks. Entity requests included
20 crystals, 14 shulkers and one frame. Compare city entity serialization
separately with the [ship and city fixture](end-city-blocks.md).
