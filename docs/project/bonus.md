# Java Edition 26.4 initial bonus chest

The optional bonus chest is a one-time Overworld operation in [spawn initialization](spawn.md). In 26.4, `MinecraftServer.setInitialSpawn` resolves the normal spawn spiral or fallback before invoking the registered `minecraft:bonus_chest` feature at the resulting respawn position. The chest can occupy any column of the final spawn chunk.

## Calling the provider

1. Finish the overlapping decoration passes and select the final spawn block. Prepare the surrounding 3×3 window of `DecorationChunk` values with X varying fastest.
2. When enabled, construct `bonus::BonusChest::new(data, source.blocks())?` and a separate stream with `bonus::random(seed, spawn.block)`. Call `features.place_bonus(&chest, window, spawn.block, &mut stream)?` once. A mismatched center, missing data or invalid window is an error. Discard the working set after a failed write.
3. `Some(Placed)` gives the chest location, signed loot seed and torch positions in placement order. `None` means no chest was written. The window now contains the updated live heightmaps, blocks and chest metadata. Compute the final lighting after these changes. Preserve the pre-placement state for any replay of an earlier generation stage.
4. Persist the requested `bonus_chest` flag in [world generation settings](fresh-save.md) and retain the initialized level flag so entering the save will not run spawn initialization again. The chest stores `minecraft:chests/spawn_bonus_chest` and its seed. The game resolves the inventory when needed.

## Randomness and search order

The stock feature receives `ServerLevel.getRandom()`. The level constructs this legacy stream with `RandomSource.create()`, which uses a runtime-unique seed. Two fresh servers with identical world seeds can choose different columns and loot. For reproducible output, CrabGen derives an independent legacy factory from the world seed, uses the name `crabgen:bonus_chest`, then forks a positional stream at the final spawn block. For direct comparisons, pass the same explicit legacy stream to the probe and Rust. Neither approach consumes any terrain or decoration stream.

The feature shuffles the sixteen absolute X values and then the sixteen Z values independently. It scans X in the outer loop and reuses the Z permutation for each X. The candidate Y comes from the live `MOTION_BLOCKING_NO_LEAVES` first available height. Air and states with empty collision shapes are eligible. A solid leaf block can therefore reject a column. At the exclusive build ceiling, stock stops on the selected column, the level rejects the chest write and no loot seed is consumed. The provider reports no placement in that case.

A successful write uses the default chest state and one signed random long for loot. Torch attempts follow north, east, south and west. Each checks the block below for upper center support. The destination can already be occupied and may be in an adjacent chunk. Fences can support torches, while a leaf's full collision face is insufficient.

## Reproducing the comparison

Use a [prepared cache](version-data.md), a local 26.4 server JAR and a compatible JDK. Run from the repository root. [BonusVectors.java](../../test/vanilla/BonusVectors.java) invokes the stock feature in a controlled level view with real block states and chest loot assignment. It runs without a server or gameplay ticks.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/BonusVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/bonus-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1g -XX:ActiveProcessorCount=2 -cp ('.' + [IO.Path]::PathSeparator + $cp) BonusVectors bonus.nbt
    if ($LASTEXITCODE -ne 0) { throw "Bonus chest probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_BONUS = Join-Path $run.FullName bonus.nbt
cargo test --locked -j 2 -p crabgen-java-26-4 --release --lib bonus:: -- --include-ignored
```

The local fixture SHA-256 was `119bd9c15fb723e4e2811169b51ccbd7afc9911a2c80b43c7e431d5d4c90e59a`. Both the empty collision and torch support decisions matched all 37,840 stationary states. The 384 trials cover open ground, mixed obstruction, a single eligible corner, full obstruction, default Superflat height and the exclusive ceiling. They compare 26,101 ordered column reads, 256 chests, 728 torches including 93 cross-chunk writes, loot table names, seeds and the next random long. A Superflat integration case checks a boundary torch, chest NBT and updated heightmaps on both sides.

The fixture deliberately controls the level stream and inputs. It does not cover runtime-dependent collision behavior, subsequent physics updates, inventory opening or entity spawning around the new blocks.
