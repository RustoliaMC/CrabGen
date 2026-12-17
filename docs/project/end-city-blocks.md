# Java 26.4 End city placement

Prepare [`CityBlocks::new(&data, terrain.blocks())`](../../versions/java-26-4/src/end_city_blocks.rs)
once for workers sharing an End block registry. Resolve
[End city starts](end-city.md) with the same seed. For each target call
`place_with` on the city's references in `pieces::linked` order.
Start one counted decoration stream at structure index 20 of step 4.
The registry includes all structures assigned to the step. Regions sharing a
target must preserve prior writes and neighbor state during shape updates.

The city template's `OW` flag determines whether a placed air block can
clear an existing block. The writable clip spans the target's X and Z
coordinates and Y from 1 through 255. Template entities are ignored. After
each piece, the data markers emit requests at their rotated coordinates.
The serialized structure start does not change during placement.

* Apply each `Effect::Template` immediately. Pass block entity loads
  to `template_entities::block` and subsequent chest assignments to
  `template_entities::loot`. The chest below its marker takes a second
  seed after the template itself assigned the first. A later replacement
  can remove an earlier block entity.
* Save sentries with `Entity::shulker(at, uuid)`. They bypass spawn
  finalization and region trait draws. Vanilla uses a private random float
  times 360 for the initial yaw. CrabGen uses a UUID-derived private stream
  for repeatability. A recorded yaw can be supplied via `Entity::rotation`.
* Save ship treasure frames with `Entity::elytra(at, facing, uuid)`.
  The frame moves 15/32 of a block from the center, against its facing
  direction, while staying in the marker's chunk. The attachment position,
  item and facing are all required. For reproducible fresh records use
  `stable_uuid` with `Dimension::End` and the type key `minecraft:shulker`
  or `minecraft:item_frame`.

## Stock comparison

Use the [prepared cache](version-data.md) and the pinned 26.4 server JAR.
From the checkout root, run the following PowerShell commands. The probe
loads a game test server without ticking and records ordinary placement
through a level proxy on generated End terrain. It places each isolated
start in X then Z target order. This test excludes later End features,
live entity ticking and interactions between different cities.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/EndCityBlockVectors.java).Path
$trial = (Resolve-Path test/vanilla/TerrainVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/end-city-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) EndCityBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "City placement probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_END_CITY_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- end_city_blocks:: --include-ignored
cargo test --locked -p crabgen --lib -j 3 -- save::entities::city:: --include-ignored
```

The four seed-zero starts at (26, -120), (-77, -139), (106, 127)
and (-136, -16) cover 250 pieces across 163 target chunks and all four
ship orientations. The [placement test](../../versions/java-26-4/src/end_city_blocks/tests.rs)
matched 144,593 initial terrain samples and 196,611 events, including
98,203 block writes, 98,047 neighbor notifications and 253 block entity
lookups. All counted draws and random continuations matched. Of 88
magenta wall banners, ten lost their support at a chunk edge before the
next target placed the backing blocks. Wall banners check solid material
behind them, which allows stair backs that fail a full-face support test.

The 108 retained block entities matched in full, comprising 78 banners,
17 loot chests, five ender chests, four dragon heads and four brewing
stands. The [entity test](../../src/save/entities/city.rs) reproduced
104 sentries and four elytra frames before and after stock reload, using
the recorded UUIDs and sentry yaws. These two inputs are private to the
stock process. The test separately checks deterministic sentry creation
and frame ownership at negative chunk boundaries.
