# Java Edition 26.4 structure residents and world settings

## Generation order

Pass [`spawn_traits::Difficulty`](../../versions/java-26-4/src/spawn_traits.rs)
to `StructurePass::with_difficulty` and `BastionBlocks::with_difficulty`
before traversing the world. Both default to normal. Set this once per
world, including when two jobs share the same seed. Keep it separate
from two other settings.

- The `spawn_mobs` game rule gates [initial creature population](population.md).
  A structure can create a resident with that rule disabled.
- The world border affects the on-ground placement test for initial
  creatures. A resident placed directly by a structure has no such test.

The placement callback must run before advancing the region random
source. Omitting a resident at save time would leave later draws shifted.
Difficulty also affects whether two kinds of structure marker change
the block underneath them.

## Peaceful

The stock entity type checks whether it can be created in the actual
level. Templates use this check even when the entity has existing NBT.
The following cases use the fresh world difficulty before any ticks.

| Source | Peaceful behavior |
| --- | --- |
| Swamp hut | Set the placed flags for witch and cat. Skip the witch and finalize the cat with the unadvanced stream. |
| Monument | Skip the elder guardian. Keep water scheduling. |
| Ocean ruin | Skip the drowned and the marker's air or water write. |
| Woodland mansion | Skip the evoker and vindicator and their marker air writes. Keep allays. |
| Igloo or abandoned village | Omit the zombie villager. Other village residents remain. |
| Nether bastion | Keep ordinary piglins. Omit piglin brutes and hoglins. |

The End city's shulkers and item frames are permitted. A placed mob
spawner is a block entity and does not create a mob at generation time.

## Equipment and zombie traits

For a fresh chunk at game time zero and inhabited time zero the special
difficulty multiplier is 0.125 on hard and zero on the other three
settings. This provider has no simulation of later local difficulty.

1. A piglin retains the template weapon and rolls gold armor from head to
   feet. A vindicator has an iron axe. A drowned can roll a trident or a
   fishing rod. Zombie villagers can gain an iron weapon or tool with
   probability 5% on hard and 1% on easy and normal.
2. On hard a zombie villager has a 1.875% armor chance. The tier starts
   among leather, copper and gold. Three promotion rolls can bring it up
   to chainmail, iron or diamond. After the head slot each remaining
   slot has a 10% chance to stop the sequence.
3. Test the main hand first, then occupied armor slots from feet to head.
   On hard the chances are 3.125% and 6.25% respectively. Other settings
   still consume the chance draws for occupied slots.
4. For a successful roll, draw a base cost in 5 through 7. Add the two
   enchantability-dependent draws and one, then apply the two-float
   spread and round. The largest reachable cost is 23. The
   [ordered tables](../../versions/java-26-4/src/spawn_traits/enchantments/choices.rs)
   cover the 32 relevant equipment types and these costs. Select by
   weight, exclude incompatible choices and halve the continuation cost
   after each additional selection. The saved stack gets the
   `minecraft:enchantments` component.

Drowned and zombie villagers also roll pickup and door breaking on the
region stream. Hard enables both outcomes. Private zombie attributes
use a separate random source. A leader receives additional reinforcement
and maximum health modifiers, takes full adjusted health and can break
doors. UUID-derived private draws keep CrabGen's results repeatable.
Stock assigns a fresh private seed at runtime, so identical world seeds
can produce different private bonuses. The probe supplies that seed
explicitly. [Chicken and zombie nautilus riders](riders.md) save the
passenger state observed at vehicle insertion. The equipment path
assumes ordinary dates outside the Halloween event.

## Reproduce the comparison

Use PowerShell 7 and the [local stock classpath](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Start in the project root with the prepared 26.4 cache and retain
`$cp`. The [probe](../../test/vanilla/DifficultyVectors.java) uses
a fresh game test level with `spawn_mobs` disabled and no server tick loop.

```powershell
$files = (Resolve-Path test/vanilla/TrialBlockVectors.java, test/vanilla/SettlementBlockVectors.java, test/vanilla/DifficultyVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/spawn-settings-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -d . -cp $cp @files
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp ".;$cp" DifficultyVectors verified.nbt
} finally {
    Pop-Location
}
$env:CRABGEN_DIFFICULTY = Join-Path $run.FullName verified.nbt
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked -p crabgen-java-26-4 -p crabgen --lib -- spawn_traits:: difficulty::controlled_residents --include-ignored
```

The fixture contains the stock Peaceful eligibility table, 736 ordered
candidate lists, 6,144 direct equipment rolls and 4,320 attempted
residents. The resident cases cover both piglin weapons, vindicators,
drowned and zombie villagers. For each species or weapon there are 32
seeds per non-hard setting and 768 on hard. The comparison checks
equipment components, health, pickup, handedness, the difficulty-sensitive
attribute entries and the next region draw. It separates 96 creation
rejections and 22 mounted residents from 4,202 unmounted residents.
Ten of the unmounted residents are zombie leaders. These counts describe
the targeted fixture.
