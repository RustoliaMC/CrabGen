# Trial chamber placement in Java Edition 26.4

[TrialBlocks](../../versions/java-26-4/src/trial_blocks.rs) consumes an ordered [jigsaw start](jigsaw.md) and the shared [template placement engine](template-blocks.md). Build `TrialBlocks::overworld(data, registry)` once per registry. Run `place_with(world, target, start, random, sink)` for each linked start in reference order, sharing the counted decoration stream within the trial chamber slot. `place` collects effects if processing them later is safe.

## Placement rules

- Stock trial chambers use rigid single pool elements, no waterlogging, and known shapes. Only the target chunk's live blocks are needed. No height layer is sampled. The start compound stays unchanged.
- Ignore structure blocks. Replace jigsaw connectors with the parsed `final_state` and remove their connector NBT. Unspecified properties inherit registry defaults. The replacement state is rotated like an ordinary template block. The structure void final state discards the connector.
- Piece descriptors select either no further processors or the named copper bulb degradation list. A legacy stream seeded by the absolute block position draws a float for each matching bulb rule in order, stopping at the first success. The output palette and probabilities come from the data cache. A final protected-block check reads the live target before the piece writes begin, retaining blocks tagged `features_cannot_replace`. Other named lists and nonempty inline lists are rejected.
- These processors have no cross-block accumulation. Clipping in advance skips work on outside positions without changing writes or draws. The ordered writes include the barrier before each block carrying NBT.
- Apply `BlockEntity` immediately, then honor `Changed` in the later pass. The template payload for decorated pots, dispensers, barrels, hoppers and chests includes a loot seed from the decoration stream. Vaults and trial spawners retain their template data without drawing a seed.

## Verify with stock Java

Run from the repository root with a local 26.4 JAR, JDK and prepared data cache. The [probe](../../test/vanilla/TrialBlockVectors.java) uses the game test runtime to initialize stock block entity constructors. It does not enter the tick loop. Keep the temporary world, extracted libraries and fixture local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/trial-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) TrialBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Trial block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_TRIAL_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib trial_blocks:: -- --include-ignored
```

The probe obtains six natural starts covering both pilot halos and one distant location. Seed 12345 uses (1004, 1036), (1022, 1029) and (438413, −1485440). Seed 0 uses (−22, −20), (14, 5) and (20, −18). Each target uses controlled terrain mixing the seven protected blocks, water and deepslate. The Rust test regenerates the full saved starts and compares every ordered state and position write, block entity access, raw assignment, draw count and next long against the result of stock `StructureStart.placeInChunk`. The Java side also checks write flags and verifies that the saved start does not change.

The six starts contain 1,512 pieces from 157 distinct templates. All 191 trial templates are prepared. The 459 target calls cover 729,043 writes, 1,808 block entity accesses, 1,300 decoration draws and 904 payloads. These include 274 pots, 155 dispensers, 149 vaults, 115 barrels, 105 trial spawners, 70 hoppers and 36 chests.

The probe intercepts the load through a recording block entity that retains the real entity's randomizable-container classification. It passes the same input to a fresh stock instance. Each target's `entities` list stores position, state, raw input and the result of `saveWithFullMetadata`. Placement checks the first three. Save normalization, block entity ticking and fully decorated pilot worlds have separate verification requirements.
