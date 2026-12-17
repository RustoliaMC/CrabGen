# Java Edition 26.4 stronghold block placement

The `stronghold_blocks` module builds the thirteen piece kinds returned by the [stronghold layout provider](stronghold.md). It covers both stair profiles, short connectors, turns, straight halls, prison cells, corridor chests, crossings, libraries and portal rooms.

## Calling the placer

1. Bind `StrongholdBlocks::overworld(data, blocks)?` once per registry. Keep a separate `Progress::default()` for each world.
2. At the stronghold [decoration slot](decoration.md), take `entry.random()` and pass the same mutable stream to each linked start in reference order. Call `place_with(world, chunk, start, progress, random, sink)` with live `OreWorld` reads and writes.
3. Handle every callback immediately. `Mark` queues a shape update. `Water` and `Lava` request a fluid tick with zero delay. `Chest` supplies the block position, namespaced loot table and signed loot seed. `SilverfishSpawner` requests the block entity setup in the portal room. The caller owns tick queues, postprocessing and block entity persistence.
4. When saving an owner, serialize `progress.apply(start)` to include the visited corridor chest and portal spawner flags in its ordered children. The layout stays immutable. An error can leave prior changes to the world, flags and random stream in place.

## Placement behavior

A target can change only the 16×16 columns of the writable area, Y −63 to 319 inclusive. Chests face away from a single solid wall and use a fallback search when more than one side is solid. This decision can read a neighboring block across a chunk boundary. Provide a one-block horizontal halo.

Most room shells skip existing air. Those selectors see air outside the target and skip the corresponding random draws. The portal room and unconditional brick passes draw for the full volume before checking whether each write is inside the target. The stone selector visits Y, X and then Z, with Z changing fastest. Library cobweb and hall torch decisions also cover positions outside the writable area.

Each portal room pass draws twelve eyes on the current chunk's stream. The selected frame states are then clipped to the target. If all twelve draws succeed in that pass, the placer also emits the clipped 3×3 portal surface. A portal that crosses chunks can therefore include frames from different sets of draws.

## Reproducing the stock comparison

Use a [prepared data cache](version-data.md), a local 26.4 vanilla server JAR and a compatible JDK. Run from the repository root. The probe uses stock registries, ring positions, starts and `StructureStart.placeInChunk` with a controlled world. It does not start a server or run game ticks. Keep the generated NBT and extracted libraries in the ignored run folder.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/StrongholdBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/stronghold-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) StrongholdBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Stronghold block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_STRONGHOLD_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib stronghold_blocks:: -- --include-ignored
```

The first six ring entries from each of seeds 12345 and 0 supply twelve starts. Seed 12345 also includes owner (803, 971), whose first layout attempt fails to generate a portal. Each start runs twice, once in stone and once with patterned air, cave air, water, chests and stone. Targets traverse the entire adjusted bounding rectangle in increasing chunk X then Z order. Block inputs reset per target while piece flags persist throughout each traversal.

The comparison checks 2,574 target executions, including 1,182 with writes. It compares 1,018,905 ordered block writes, 12,903 postprocessing marks, 390 lava ticks, 32 water ticks, 238 chest requests and 26 silverfish spawners. It also checks loot seeds, the stream position after each call, 705,735 counted draws and the saved piece flags. The probe covers isolated starts on synthetic inputs. Overlapping structures, persisted side effects and a naturally activated portal require separate checks.
