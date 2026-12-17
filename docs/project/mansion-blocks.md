# Woodland mansion placement in Java Edition 26.4

[MansionBlocks](../../versions/java-26-4/src/mansion_blocks.rs) places [woodland mansion starts](mansions.md) in a mutable neighborhood. Build `MansionBlocks::overworld(data, registry)` once and call `place_with(world, target, start, random, region, sink)` for each linked start in order. Keep the original start for saving.

## Placement and effects

Each child supplies a position, mirror, rotation and inclusive box. Apply the [template](template-blocks.md) inside the target's writable bounds. Skip structure blocks, restore liquid on supported states and run neighbor updates before processing the room's data markers. Template shape updates can write into adjacent chunks. The replay checks a 3×3 neighborhood, including second-neighbor stair reads. Foundations need only the target column.

Process the shared `template_blocks::Effect` values immediately. Use `template_entities::block` with the original state and optional payload to construct or replace a block entity. Preserve it across property changes, including chest splits at a chunk boundary. Apply `Loot` to the marker chest. Use `Entity::mansion(at, profile, uuid)` for each `Mansion` effect, with a distinct UUID for each resident.

Two streams advance independently.

- **Decoration** supplies the template and marker chest seeds. A data marker's position includes the mirror, while its explicit facing uses only the rotation. A marker on an existing chest consumes no draw.
- **Region** supplies resident finalization. The `region` callback returns the world's live `Xoroshiro`. A group marker draws a count from one through three. Each resident takes the follow range bonus and hand preference draws. A vindicator also consumes an axe enchantment chance draw at initial normal difficulty. Each resident request precedes an air write at its marker, including repeated writes within one group.

After every intersecting child has run, visit columns in X then Z order. The union of children reaching the lowest floor defines eligible columns. Skip a column with air at that level. Extend cobblestone downward through air and liquids, stopping at the first other block or before Y = −64.

## Reproduce the comparison

The [stock probe](../../test/vanilla/MansionBlockVectors.java) uses the game test runtime and the existing settlement and trial recorders. Run from the repository root with a JDK, the local 26.4 server JAR and the prepared cache. Keep extracted artifacts and output files private.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MansionBlockVectors.java).Path
$base = (Resolve-Path test/vanilla/SettlementBlockVectors.java).Path
$recorder = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/mansion-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $recorder $base $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) MansionBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Mansion block probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MANSION_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib mansion_blocks:: -- --include-ignored
cargo test --locked -j 3 -p crabgen-app --lib save::entities::tests::mansion:: -- --include-ignored
```

The reference calls stock start generation and placement at seed 12345. It supplies uneven stone, air and water, full brightness, normal initial difficulty and a controlled independent region seed per target. Live edits persist across the targets of each start. The replay covers 62 of 73 templates and all 12 mirror and rotation combinations.

| Start chunk | Children | Targets | Writes | Neighbor notifications | Residents |
| --- | ---: | ---: | ---: | ---: | ---: |
| (1656684, −350365) | 557 | 30 | 122,846 | 115,461 | 22 |
| (494496, 298275) | 574 | 30 | 126,717 | 119,395 | 37 |

The comparison covers 485,604 ordered events. It checks complete starts, position and state sequences, water and lava delays, leaf and anvil tick requests, 14 marker chest seeds, 149 payload loads and normalized records, 163 fresh block entity defaults, resident placement and traits, decoration draw counts and the next long on each stream.

The save test checks every field after the first reload for 36 vindicators, eight evokers and 15 allays, supplying each stock UUID. The placement test checks the independently drawn traits. The probe checks scheduled requests without advancing ticks. It leaves Java write flags, audiovisual effects, other difficulty levels, arbitrary lighting, other neighboring structures and full decorated saves outside this comparison.
