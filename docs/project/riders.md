# Java Edition 26.4 structure passengers

## Marker handling

Use [`RiderRules::load`](../../versions/java-26-4/src/template_entities/riders.rs)
once per profile. Pass the marker biome key and [difficulty](difficulty.md)
to `RiderRules::drowned`. The convenience `Drowned::draw` uses normal
difficulty and temperate ocean conditions. Village zombies use the same
biome selectors through `VillageRules`.

The vehicle becomes the root entity in the marker chunk. Its
`Passengers` list holds the rider. Stock serializes the pair when the
vehicle enters the protochunk and ignores a later attempt to insert
the passenger alone. This timing matters for two cases.

- A baby zombie villager or baby drowned first rolls a 5% chance to
  search for a chicken. The world generation region has no existing
  candidates. Only a failed search roll reaches a second 5% chance
  to create a chicken. Select plumage, sound variant and mob traits
  from the region stream. At insertion, the rider has already rolled
  pickup, follow range and handedness. Subsequent door, equipment
  and private bonus rolls still run, even though their results miss
  the snapshot. Reloading the baby adds a movement speed attribute.
- A drowned with a trident rolls a 50% chance for a zombie nautilus.
  Babies and biomes in `#minecraft:more_frequent_drowned_spawns`
  fail after the chance draw. The rider already has its equipment and
  private bonuses at insertion. Select the warm variant for
  `#minecraft:spawns_coral_variant_zombie_nautilus` and temperate
  elsewhere. Keep the single-choice variant draw, the attack target
  cooldown of 2,400 through 3,600 ticks and the mob trait draws.

## Saving

`Entity::drowned_with` and `Entity::village` take the rider UUID and
return one root, including the vehicle if present. The [encoder](../../crates/crabgen-app/src/save/entities/riders.rs)
checks duplicate UUIDs across roots and passengers. It derives the
vehicle's UUIDv8 from the first 16 bytes of SHA-256 over
`CrabGen/vehicle/v1`, one zero byte, the four rider UUID words in
big-endian order and the namespaced vehicle identifier. Apply the
standard version and variant bits. A chicken's private egg timer uses
6,000 plus the Euclidean remainder of its last signed UUID word modulo
6,000, the same convention used for [initial creatures](population.md).

## Reproduce the comparison

Start in the project root with the [stock classpath](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and prepared data cache. The [probe](../../test/vanilla/RiderVectors.java)
uses a fresh game test level without a gameplay tick loop. It captures
the protochunk tags before loading each root and saving it again.

```powershell
$files = (Resolve-Path test/vanilla/TrialBlockVectors.java, test/vanilla/SettlementBlockVectors.java, test/vanilla/RiderVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/riders-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -d . -cp $cp @files
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp ".;$cp" RiderVectors riders.nbt
} finally {
    Pop-Location
}
$env:CRABGEN_RIDERS = Join-Path $run.FullName riders.nbt
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked -p crabgen -p crabgen-java-26-4 --lib -- placed::riders:: template_entities::tests::mounted_draws --include-ignored
```

The 372 targeted cases cover normal and hard difficulty in deep ocean,
warm ocean, river, frozen river, snowy plains and plains. There were
144 chicken-mounted zombie villagers across four rotations, 36 baby
drowned on chickens, 128 adults on zombie nautiluses and 64 unmounted
drowned. These counts describe selected seeds, not population rates.

The [test](../../crates/crabgen-app/src/save/entities/tests/placed/riders.rs) matched
the next region word and complete reloaded NBT with three controls.
It supplies stock rider UUIDs and village poses, and seeds each drowned's
private random source with the bitwise complement of the region seed.
It substitutes the deterministic vehicle UUID and chicken egg timer
after checking the native timer range. It sorts attribute entries by
identifier in both records. The [settlement template tests](settlement-entities.md)
cover pose transforms separately.
