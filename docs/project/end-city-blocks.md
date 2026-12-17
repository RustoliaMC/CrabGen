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
$probes = (Resolve-Path test/vanilla/TerrainVectors.java, test/vanilla/EndCityBlockVectors.java, test/vanilla/TrialBlockVectors.java, test/vanilla/SettlementBlockVectors.java, test/vanilla/ShulkerVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/end-city-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -J-Xmx1g -proc:none -cp $cp -d . @probes
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) EndCityBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "City placement probe failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) ShulkerVectors blocks.nbt sentries.nbt
    if ($LASTEXITCODE -ne 0) { throw "Sentry constructor probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_END_CITY_BLOCKS = Join-Path $run.FullName blocks.nbt
$env:CRABGEN_SHULKERS = Join-Path $run.FullName sentries.nbt
cargo test --locked -j2 -p crabgen -p crabgen-java-26-4 --lib -- save::entities::city:: end_city_blocks:: --include-ignored --test-threads=2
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
stands. The [entity test](../../crates/crabgen-app/src/save/entities/city.rs) reproduced
104 sentries and four elytra frames before and after stock reload, using
the recorded UUIDs and sentry yaws. These two inputs are private to the
stock process. The test separately checks deterministic sentry creation
and frame ownership at negative chunk boundaries.

## Sentry identity and yaw

At the Sentry marker, Java 26.4 creates a shulker, sets its position to
the block center in X and Z and the block floor in Y, and submits it to
the level. The marker supplies no rotation. During construction the
entity creates a private legacy random source. Its initial seed combines
a process-wide sequence with `System.nanoTime()`. Two private longs
supply the UUID. The living entity constructor then takes a private
float times 360 for yaw. Pitch stays zero. Matching the marker, world
seed and region stream leaves these two private fields unconstrained.

CrabGen uses its [stable UUID](../../crates/crabgen-app/src/save/entities.rs) and seeds a
fresh private legacy source at the yaw draw. The seed is the first eight
bytes of SHA-256 over `CrabGen/shulker/v1`, a zero byte and the 16 UUID
bytes in big-endian order. This keeps the rotation reproducible without
consuming a decoration draw.

The [constructor probe](../../test/vanilla/ShulkerVectors.java) reads
marker positions from the city fixture. For each marker it creates two
ordinary stock mobs and a third shulker with controlled inputs. The test
subclass sets the independent UUID and reseeds the private source during
synched data definition, before the stock living entity constructor
draws yaw. It never sets a rotation. Ordinary constructors differed in
UUID and yaw at all 104 positions. Two independent controlled runs gave
the same 104 records. The Rust test compares every NBT field before and
after reload, including both UUID and rotation.

The [seed-zero live trial](creation.md#multi-dimension-trials) covered
144 End chunks centered at (432, −1968). Before any reload, both saves
contained 18 shulkers and one frame in the same ten chunks, in the same
per-chunk order. The ordinary frozen stock save differed from CrabGen
in all 19 UUIDs and all 18 shulker yaws. All other fields matched. All
18 CrabGen shulkers matched the controlled probe in full. Normal save
comparisons retain the native differences.
