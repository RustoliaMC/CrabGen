# Java Edition 26.4 structure residents and world settings

## Generation order

Pass [`spawn_traits::Difficulty`](../../versions/java-26-4/src/spawn_traits.rs)
to `StructurePass::with_difficulty` and `BastionBlocks::with_difficulty`
before traversing the world. Both default to Normal. Set this once per
dimension and job, including when two jobs share the same seed. Keep
it separate from two other settings.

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
The following cases use the base difficulty regardless of the clock.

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

The four base difficulty variants preserve fresh-world behavior. For an
existing save read [the dimension's settings](inheritance.md), map the
saved difficulty to the same base variant and call
`base.with_multiplier(settings.local_multiplier())?`. Pass the result
through the same placement API. Use `difficulty.base()` for decisions
that depend only on the world setting and `difficulty.multiplier()` for
local chances. A validated profile keeps the exact binary32 value.

| Base difficulty | Fresh multiplier | Allowed multiplier in new, uninhabited chunks |
| --- | --- | --- |
| Peaceful, Easy | 0 | 0 |
| Normal | 0 | 0 through 0.25 |
| Hard | 0.125 | 0.125 through 0.875 |

The constructor rejects nonfinite values and values outside the
corresponding interval. The calculation uses Overworld clock ticks and
the moon brightness in the target dimension, with inhabited time zero.
A given world may therefore require different profiles for its Overworld
and Nether expansion. The provider performs no clock advancement or
live mob simulation.

1. A piglin retains the template weapon and rolls gold armor from head to
   feet. A vindicator has an iron axe. A drowned can roll a trident or a
   fishing rod. Zombie villagers can gain an iron weapon or tool with
   probability 5% on hard and 1% on easy and normal.
2. A zombie villager's armor chance is 15% times the multiplier. The
   tier starts among leather, copper and gold. Three promotion rolls can
   bring it up to chainmail, iron or diamond. After the head slot each
   remaining slot has a 10% chance to stop the sequence on Hard and
   25% on Normal.
3. Test the main hand first, then occupied armor slots from feet to head.
   Enchantment chances are 25% and 50% times the multiplier respectively.
   Occupied slots consume the chance draws even at zero.
4. A successful roll draws a base cost from 5 through
   `5 + floor(17 × multiplier)`, including a draw when the span is zero.
   Add the two enchantability-dependent draws and one, then apply the
   two-float spread and round. The largest reachable cost rises from
   23 on a fresh Hard world to 37. The [ordered tables](../../versions/java-26-4/src/spawn_traits/enchantments/choices.rs)
   cover 32 relevant equipment types, maximum levels, expiring armor
   choices and incompatibilities. For example, a trident may combine
   Channeling and Loyalty. Riptide excludes both. Select by weight and
   halve the continuation cost after each additional selection. The
   saved stack gets the `minecraft:enchantments` component.

Drowned and zombie villagers also roll pickup and door breaking on the
region stream. Private zombie attributes use a separate random source.
An extra follow-range modifier applies when a private double multiplied
by 1.5 and the local multiplier exceeds one. A leader receives additional reinforcement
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
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp ".;$cp" DifficultyVectors aged.nbt --aged
} finally {
    Pop-Location
}
$env:CRABGEN_DIFFICULTY = Join-Path $run.FullName verified.nbt
$env:CRABGEN_AGED_DIFFICULTY = Join-Path $run.FullName aged.nbt
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --locked -p crabgen-java-26-4 -p crabgen-app --lib -j 2 -- spawn_traits:: difficulty:: --include-ignored --test-threads=2
```

The fresh fixture contains the stock Peaceful eligibility table, 736 ordered
candidate lists, 6,144 direct equipment rolls and 4,320 attempted
residents. The resident cases cover both piglin weapons, vindicators,
drowned and zombie villagers. For each species or weapon there are 32
seeds per non-hard setting and 768 on hard. The comparison checks
equipment components, health, pickup, handedness, the difficulty-sensitive
attribute entries and the next region draw. It separates 96 creation
rejections and 22 mounted residents from 4,202 unmounted residents.
Ten of the unmounted residents are zombie leaders. These counts describe
the targeted fixture.

The independent `--aged` fixture checks three later local profiles.
Normal at 816,000 Overworld clock ticks and moon brightness 0.5 gives
a small positive multiplier with a zero base cost span. At 1,536,000
ticks under a full moon, Normal and Hard reach 0.25 and 0.875. Each
profile has 32 items, 37 candidate costs, 192 provider seeds per item
and 384 resident seeds for each species or weapon. Together these cover
3,552 ordered candidate lists, 18,432 direct rolls and 5,760 residents
including 36 mounted cases. The unmounted zombies include 44 leaders
and 182 with the extra follow-range modifier.
