# Java 26.4 settlement entities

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
block fail explicitly.

## Village residents

Load `template_entities::VillageRules` once from the prepared cache. Inside
each village pool placement call
`rules.resident(*nbt, finalize, biome, region)` with the live region stream.
Use the actual spawn biome for farm animals. Retain accepted residents
in placement order. Their `id()` and `at()` supply the type and floored
position for stable identities and entity store ownership. Some anchors,
especially the desert camel's, differ from that block. At record assembly
call `Entity::village(&resident, uuid)`.

Each template animal finalizes independently. A stored random follow
range bonus prevents two new double draws. The hand preference draw
still occurs. Cats draw coat and sound after common mob finalization.
Cows, pigs and sheep draw appearance before it, using the same biome and
sound rules as [initial population](population-rules.md). Horses roll new
coat, markings, maximum health, speed and jump strength. Reload clamps
health to that maximum. Armor stands keep their poses and equipment and
consume no mob rolls. Villagers retain their template profession, subtype
and age, including the actual negative age of a baby.

Zombie villagers use UUID-derived private reinforcement and knockback
values as described for [drowned](template-entities.md), with the hash
domain `CrabGen/zombie_villager/v1` followed by one zero byte. Region
draws still determine babies, handedness, follow range and equipment.
A [chicken jockey](riders.md) places the zombie villager in its
mount's passenger list. Unknown profiles and extra template fields
are rejected.

These records model a full chunk immediately after loading. They assume
the selected [difficulty](difficulty.md), no existing chickens, no Halloween event and a
day-zero full moon outside witch huts. Earlier protochunk saves can differ.
The stock placement probe saw cushion yaw of −450° become −90° at reload
and one horse's health fall from 24 to its new maximum of 18. Establish
the exact protochunk boundary against saved vanilla records before using
these values as a pre-load comparison.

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

The village replay starts with the actual cached template inputs. All 54
residents from the 483 village templates matched after reload. An extra
64 cat cases covered all 11 variants. Six supported zombie villager
controls matched, including juveniles and each iron weapon. One additional
chicken jockey matched the expected mount. All cases matched the next
region long at the end of each placement. The comparison supplies the
reference UUID and the two private zombie bonuses, sorts attribute entries
by ID and checks all other fields and list order. The world proxy uses
snowy plains for each template, including those from other village climates.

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
cargo test --locked -j 3 -p crabgen-app --lib -- save::entities::tests::settlement save::entities::tests::village --include-ignored
```

For the independent nine-start placement replay, set
`CRABGEN_SETTLEMENT_BLOCKS` to the NBT output of
`SettlementBlockVectors` and run the following check. All 124 defaults
and 98 loaded records matched, including repeated updates.

```powershell
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- defaults_and_assignments_from_natural_starts --ignored
```
