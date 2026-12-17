# Java 26.4 settlement block entities and cushions

[Template payloads](template-entities.md) also cover the stock village and
abandoned camp catalogs. Use `template_entities::block` for the oriented
state at the destination. A call with `None` returns the fresh block
entity for supported settlement states, if any. Replace that record on
the subsequent block entity effect using `Some(*nbt)`. Preserve the record
on property updates and discard it when the block is replaced.

The fresh and assigned records can differ even with empty inventories.
Brewing stand totals start at zero and become 400 ticks and 20 fuel
units on loading the stock template. Furnaces, blast furnaces and smokers
write integer counters and a float speed multiplier. Signs convert plain
text to strings. Empty banners omit the patterns list. Campfires retain
four cooking and four total times. Oxidized copper chests use the chest
block entity ID. Loot tables take precedence over empty inventories.
Bells, empty lecterns, creaking hearts and copper golem statues save
metadata only. Beds do not produce records.

Use `Entity::cushion(*nbt, uuid)` with a transformed pool effect and a
[stable UUID](entities.md). The absolute block anchor, fractional position
and dye color survive loading. Yaw takes the signed remainder by 360,
including normalization of negative zero. The entity consumes no region
random numbers. Unexpected fields, dye names or a position in a different
block fail explicitly. Village living entities require separate spawn
finalization.

## Verification

[SettlementEntityVectors](../../test/vanilla/SettlementEntityVectors.java)
uses the stock game test level without entering the server tick loop.
It places each of 483 village templates once and all 297 camp templates
at four rotations in air. The test captures block defaults and assignments
from real block entities. It also records the entity payloads before and
after a stock reload. The Rust checks matched all 2,436 defaults, all
2,436 assigned records and all 896 reloaded cushions, including 277
changes to rotation. The cushion check starts with the placement-time
record and supplies its reference UUID. The placement transform is
tested separately.

Use the [prepared data](version-data.md) and pinned server JAR. Run from
the repository root with a JDK configured in `JAVA_HOME`.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/SettlementEntityVectors.java).Path
$trial = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/settlement-entities-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $trial $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) SettlementEntityVectors entities.nbt
    if ($LASTEXITCODE -ne 0) { throw "Entity probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SETTLEMENT_ENTITIES = Join-Path $run.FullName entities.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- defaults_and_assignments_across_the_complete_stock_catalog --ignored
cargo test --locked -j 3 -p crabgen --lib -- save::entities::tests::settlement --include-ignored
```

For the independent nine-start placement replay, set
`CRABGEN_SETTLEMENT_BLOCKS` to the NBT output of
`SettlementBlockVectors` and run the following check. All 124 defaults
and 98 loaded records matched, including repeated updates.

```powershell
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- defaults_and_assignments_from_natural_starts --ignored
```
