# Outposts, trail ruins and ancient cities in Java Edition 26.4

[RelicBlocks](../../versions/java-26-4/src/relic_blocks.rs) places [jigsaw starts](jigsaw.md) using the [shared template engine](template-blocks.md). The prepared 26.4 cache supplies 11 outpost templates, 84 trail ruin templates and 58 ancient city templates.

## Calling the provider

Build `RelicBlocks::overworld(data, registry, seed)` once per world. Call `place_with(world, chunk, start, random, sink, feature)` for each referenced start in order. Preserve the counted stream across every start in the same decoration slot. The operation leaves the saved start unchanged.

- Supply live neighborhood blocks. The template pass reads at most one block across a chunk boundary for water. A 3×3 neighborhood covers these reads. Outpost terrain projection uses the target's frozen first-free `WorldSurfaceWg` height.
- Apply [template effects](settlement-blocks.md#integration) as they arrive. A later wet state write can affect a newly loaded block entity. Initialize fresh block entities using `template_entities::block` with no payload, then apply explicit loads using the provided compound. The provider handles ominous banner components and patterns, skulls, comparator output, initial vibration listeners, brushable loot, furnaces, campfires and chests.
- Finalize a caged allay or iron golem with `VillageRules::resident` using the live region stream. Save via `Entity::village`. The template supplies the follow range bonus, so these residents need just the fresh hand preference draw. Preserve the template motion and persistence, then save the transformed pose and other fields with a fresh UUID.
- Dispatch the placed feature `minecraft:sculk_patch_ancient_city` synchronously at the supplied origin on the same decoration stream. Feature writes and any extra neighborhood requirements belong to the dispatcher.

## Processor order

The shared [pool visitor](../../versions/java-26-4/src/template_blocks/pool.rs) clips children against the writable target bounds. List elements run every member in order at the same transform. Each member sees prior writes.

**Outposts** use legacy templates. Resolve each connector before applying its named processor. The overgrowth overlay uses a local legacy random draw at each translated position. Terrain-matching elements project onto the frozen surface before the final air and structure-block filter.

**Ancient cities** use modern templates that ignore structure blocks first and can write air. Processor lists can restrict decay to tagged blocks, substitute damaged states through ordered random predicates and reject writes to protected live blocks. Decay and rule matching start separate coordinate-seeded streams. Water can extinguish a lit candle on placement.

**Trail ruins** apply ordinary replacement rules before capped loot substitutions. Each cap independently shuffles the complete retained block list using the world seed and template origin. Count only eligible replacements. The rare pass sees the common pass's substitutions. Derive each loot seed from the replacement's world position. Clipping earlier would change both the number of finds and their locations.

## Reproduce the stock comparison

Run from the repository root with a JDK, the local unmodified 26.4 server JAR and the prepared cache. The [placement probe](../../test/vanilla/RelicBlockVectors.java) shares the settlement and trial recorders. The [entity probe](../../test/vanilla/SettlementEntityVectors.java) saves and reloads stock entities using the game test runtime. Neither probe enters the game tick loop. Keep extracted files and fixtures local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/RelicBlockVectors.java).Path
$base = (Resolve-Path test/vanilla/SettlementBlockVectors.java).Path
$entities = (Resolve-Path test/vanilla/SettlementEntityVectors.java).Path
$recorder = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/relic-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $recorder $base $probe $entities
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) RelicBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Relic block probe failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) SettlementEntityVectors entities.nbt
    if ($LASTEXITCODE -ne 0) { throw "Outpost entity probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_RELIC_BLOCKS = Join-Path $run.FullName blocks.nbt
$env:CRABGEN_SETTLEMENT_ENTITIES = Join-Path $run.FullName entities.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib relic_blocks:: -- --include-ignored
cargo test --locked -j 3 -p crabgen-app --lib save::entities::tests::village:: -- --include-ignored
```

The 15 natural starts use seeds 0 and 12345. All three trail ruins use the game test level seed 0 for archaeology. Controlled terrain includes soil, air, ice and water, plus protected bedrock in the cities. Writes persist across targets of each start. The two cities include both the camp and ice box lists.

| Family | Starts | Target calls | Writes | Water ticks | Explicit payloads |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pillager outpost | 10 | 250 | 16,592 | 2,452 | 96 |
| Trail ruins | 3 | 72 | 10,968 | 69 | 290 |
| Ancient city | 2 | 496 | 104,030 | 7,601 | 96 |

The replay compares complete starts, 142,743 ordered events, 482 raw and normalized block entity loads, 536 fresh block entity defaults, decoration draws and next longs. It checks 210 common and 77 rare archaeology records. The 21 resident requests include 12 allays and nine iron golems. Separate controls verify nine caged residents after reload and the next region draws.

The placement probe substitutes one test draw at each of 46 sculk calls, checking the feature ID, origin, draw and position in the event sequence. This isolates dispatch from the configured feature. The comparison excludes full feature writes, Java write flags, audiovisual events, ticking and complete decorated-world parity.
