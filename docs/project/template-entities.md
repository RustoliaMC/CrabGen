# Java 26.4 structure template entity records

The [placement converter](../../versions/java-26-4/src/template_entities.rs)
and [entity helpers](../../src/save/entities/templates.rs) interpret effects
from the [template engine](template-blocks.md) for fresh igloos, shipwrecks,
ocean ruins and trial chambers. Process the effects in their original order.

## Blocks and markers

1. For a block type change remove the previous block entity. Preserve it
   across property changes of the same block, including waterlogging.
2. For `Effect::BlockEntity` call `template_entities::block` with the
   registry, absolute coordinates, oriented state and `Some(*nbt)`. Store
   the result at that position. If a ruin places a chest with no input NBT,
   `None` as input creates an empty chest. A 26.4 red bed has **no block
   entity**. Both halves exist in frozen chunk (1011, 1029) with only the
   igloo furnace present in the saved block entity list.
3. For the chest under `IglooChest` use `loot(at, IGLOO_LOOT, loot_seed)`.
   For a marine `Loot` marker use its supplied table. Replace the empty
   chest payload with this result. The earlier placement seed alone does
   not persist without a loot table. Omit a zero loot seed.
4. Save the resulting full metadata with the [terrain encoder](complete-records.md)
   and the appropriate packing mode. Each payload already includes ID,
   coordinates and components. Assign `keepPacked` only in the encoder.

The converter widens stock furnace and brewing counters to integers,
supplies timing defaults, keeps the potion stack, and converts the igloo
sign's literal text to string lists. The filtered sign lines equal the
ordinary lines and drop out on serialization. Suspicious gravel and sand use a
`minecraft:brushable_block` entity with its archaeology table and seed.
These rules cover the stock payloads. They do not implement arbitrary
custom sign components, inventories or processors.

## Trial chamber block entities

Pass [trial chamber effects](trial-blocks.md) through the same
`template_entities::block` function. The [trial converter](../../versions/java-26-4/src/template_entities/trial.rs)
uses the oriented state to identify the block entity. All stock trial
chamber blocks requiring a block entity supply a template payload.

- Persist container loot tables and nonzero seeds. Discard the temporary
  seed for ordinary inventories. Preserve the hopper transfer cooldown
  and the dispenser's supplied item stack.
- Preserve all four decorative pot sherds and either its single item
  stack or its loot assignment.
- Keep both normal and ominous trial spawner registry keys for the same
  spawner family.
- Preserve the vault key item. Omit the default normal reward table and
  retain the ominous table. Both vault types start with empty
  `server_data` and `shared_data` compounds.

The [trial replay](../../versions/java-26-4/src/template_entities/tests/trial.rs)
compares `template_entities::block` to the result of a stock instance's
`loadWithComponents` and `saveWithFullMetadata`. All 904 assignments in
six natural starts matched exactly, including 274 pots, 155 dispensers,
149 vaults, 115 barrels, 105 trial spawners, 70 hoppers and 36 chests.
A separate scan accepted the 45 non-marker block entity inputs in the
191 stock trial templates. Neither check advances simulation or asserts
that subsequent world writes leave each entity intact.

Follow the [trial probe instructions](trial-blocks.md) to set
`CRABGEN_TRIAL_BLOCKS` and `CRABGEN_DATA`, then run the conversion tests.

```powershell
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- template_entities::tests::trial --include-ignored
```

## Residents and drowned

Use `Entity::igloo(*nbt, uuid)` for the transformed villager and zombie
villager payloads. Keep the transformed fractional position, rotation,
motion, ground and fire values. The template's source UUID is replaced.
The loaded villager retains its trades with default values omitted.
Both entities keep the stock attribute data. They skip ordinary mob
finalization in these templates.

At a `Drowned` marker call `Drowned::draw(&mut region)` on the same
live region stream used for previous placements. Supply its result,
position and [stable UUID](entities.md) to `Entity::drowned`. The normal
fresh-world profile assumes zero special difficulty multiplier, deep
ocean rules, no accessible chickens and no Halloween event. It accounts
for the common spawn traits, baby roll, equipment, shell and conditional
draws. Chicken and zombie nautilus mounts require passenger handling.
Those branches return `Error::Vehicle` and the caller must abort the
placement. The result cannot be saved as a lone drowned.

Stock uses an independently created entity random source for reinforcement
chance and knockback. The two frozen pilot saves agree on the region traits
for the drowned in chunk (1020, 1020), while the UUID and both private
bonuses differ. The stable implementation seeds a private legacy stream
with the first eight SHA-256 bytes over ASCII `CrabGen/drowned/v1`, one
zero byte and the four UUID words in big-endian order. It applies the
same draws as stock at attribute creation. `Entity::drowned_with` accepts
explicit bonuses for comparisons. Loading a saved zombie also materializes
the movement speed attribute, even for adults. This encoder targets the
loaded full-chunk record.

## Evidence and reproduction

[TemplateEntityVectors](../../test/vanilla/TemplateEntityVectors.java)
initializes a private game test level and never enters the server tick
loop. It runs actual igloo placement at all four rotations, compares
container loading and marker changes, and creates controlled drowned
spawns with separate seeded region and entity streams. It reloads the
drowned before their final save. The probe rejects Halloween dates.

The [Rust replay](../../src/save/entities/tests/placed.rs) matched all 16
igloo block entities, eight resident entities, eight container cases and
four subsequent chest loot assignments. Of 256 drowned controls, 250
matched both streams' next long and all saved fields. The six unsupported
cases were identified correctly, three each for chicken and zombie
nautilus mounts. Neither frozen pilot nor the zero-origin square contained
a passenger record. Both pilot drowned records matched when supplied
with their respective UUID and private bonuses.

Entity comparisons sort just the `attributes` entries by ID. Independent
stock JVM launches produced different orders for identical attribute
maps. The comparison still checks the complete typed entries, including
their modifiers, and preserves all other list order. It makes no claim of
byte-identical entity NBT or world-seed recovery of private randomness.

Use the pinned 26.4 JAR, [cache with reports](version-data.md), both
stopped frozen pilots and a local JDK. Run from the repository root.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/TemplateEntityVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/template-entities-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) TemplateEntityVectors entities.nbt
    if ($LASTEXITCODE -ne 0) { throw "Entity probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_TEMPLATE_ENTITIES = Join-Path $run.FullName entities.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- template_entities::
cargo test --locked -j 3 -p crabgen --lib -- save::entities::tests::placed --include-ignored
```
