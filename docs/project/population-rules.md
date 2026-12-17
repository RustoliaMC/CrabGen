# Live initial creature placement in Java Edition 26.4

[Rules](../../versions/java-26-4/src/population_rules.rs) applies the
[initial population loop](population.md) to one decorated, lit Overworld
chunk. The caller supplies the same `Terrain` used to generate the chunk
and its 26 packed light sections. Construct `Rules::load(&data, &terrain)`
once and call `rules.plan(&terrain, &chunk, &light)` independently for each
chunk. A successful plan contains insertion-ordered residents and the
selection summary. An error leaves the caller's chunk unchanged.

## How the checks use live data

The population phase starts a new `WorldGenRegion` in the stock
`ChunkStatusTasks` path. Its `worldgen_region_random` source starts from
the chunk's minimum block X and Z at Y = 0. Decoration draws do not carry
over. The independent legacy stream selects and walks groups and supplies
the final yaw.

The initial on-ground check uses the original block after land pathfinding
adjustment. It checks the default world border, support below the creature
and empty spawn space at foot and head height. A failure starts a walk.
Foxes and pandas bypass this gate. All species use the clamped collision
box and a placement check at the floored clamped position. A failure
there retries without a walk. The collision box remains in the center
chunk because the generator clamps its center a full width from each
horizontal boundary. Light propagation itself still needs neighbors.

The placement rule uses raw brightness above eight, the species' support
tag and the actual biome. Polar bears in frozen oceans switch to the
alternate support tag. Turtles require sand below and Y below 67. The
final obstruction check rejects liquid inside the bounds. Initial
creatures can share a position with earlier members. Tests retain these
duplicates and compare saved records as multisets.

The empty-view block predicates are verified for all 37,840 states and
19 initial species. The collision test resolves empty and full blocks
and uses conservative block occupancy for many nonempty partial shapes.
It does not reproduce arbitrary voxel intersections, neighboring shapes
extending outside a block or moving collisions. The current coverage is
the two frozen pilot volumes described below.

## Species and independent randomness

| Species | Finalization and persistence |
| --- | --- |
| Cow, chicken, pig | Biome-selected coat and region-selected sound. Pig steering starts idle. |
| Wolf | First coat selected by biome, inherited by its pack. Each member draws a sound. Wild wolves start with eight health. |
| Fox | First type inherited by the group. Later members can be juveniles. A region draw can equip a main-hand item. |
| Rabbit | Each member draws a coat before applying the group coat. Subsequent members are juveniles. |
| Polar bear | Subsequent members are juveniles. The age roll still consumes a float. |
| Sheep | Weighted dye color table for the farm animal biome category, with an extra rare pink draw on the common branch. |
| Armadillo | Initial idle pose and ordinary age selection. |

All 19 creatures in the vanilla Overworld population tables now have
initialization and save rules. The two pilot squares contain the nine
species listed above. A separate stock probe exercises the other ten.

| Species | Finalization and persistence |
| --- | --- |
| Horse | Inherit group coat. Roll markings, health, movement speed and jump strength for each horse. |
| Donkey | Roll health. Start without a chest. |
| Llama | Roll strength, then select or inherit coat and roll health. Start without a chest. |
| Camel | Initialize tame with an upright pose on day zero. |
| Goat | Roll jump and ram cooldowns before temperament and horn state. Juveniles have reduced attack damage. |
| Frog | Select the biome variant and initialize the jump cooldown. Later members consume an age draw. No age fields are saved. |
| Mooshroom | Start red, without the ordinary cow appearance and sound rolls. |
| Panda | Draw two genes. Lazy pandas move more slowly. Two weak genes reduce health. |
| Parrot | Select one of five plumages. No age draws or saved age fields. |
| Turtle | Store the floored spawn position as home. Start without an egg. |

`SpeciesRules::load(&data)` exposes the same finalization step for
controlled inputs. Supply an accepted request, its actual biome,
the preceding successful member of its group or `None` for the first,
and the live region stream to `finalize`. Group identity and accepted
counts must agree. Horses and llamas use the ordinary five percent
juvenile roll for later members. Camels, donkeys and pandas use twenty
percent. These rules cover initial population under default settings.
Ticks, later natural spawning and breeding are separate.

[The entity adapter](../../crates/crabgen-app/src/save/creatures.rs) takes a seed and the
complete ordered resident slice. Append its result to the chunk's
structure entities before calling `save::entities::encode`. Entity UUIDs
use `stable_uuid` with the floored position, type and zero-based occurrence
at that position. Two initial timers use entity-local randomness in
vanilla. Chicken `EggLayTime` and armadillo `scute_time` each use 6,000
plus a bounded draw below 6,000. CrabGen instead takes the signed fourth
UUID word modulo 6,000 with a nonnegative remainder and adds 6,000.
Neither replacement consumes placement or region draws.

## Reproduction

Use a [local 26.4 cache with reports](version-data.md#prepare-a-cache),
the frozen saves under `test/runs/pilot/02-frozen` and
`test/runs/zero-origin/01-frozen`, and the Python environment used by
the [vanilla controller](vanilla-26.4.md). Follow the
[Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
with JDK 25 and keep `$run` and `$cp`. From the repository root in
PowerShell 7 run the following with fresh output filenames.

```powershell
$probe = (Resolve-Path test/vanilla/PopulationRuleVectors.java).Path
$bootstrap = (Resolve-Path test/vanilla/BranchVectors.java).Path
$creatures = (Resolve-Path test/vanilla/CreatureVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -cp $cp -d . $probe $bootstrap $creatures
    if ($LASTEXITCODE -ne 0) { throw "Rule probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes PopulationRuleVectors rules.txt
    if ($LASTEXITCODE -ne 0) { throw "Rule probe failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $classes CreatureVectors creatures.nbt
    if ($LASTEXITCODE -ne 0) { throw "Creature probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_POPULATION_RULES = Join-Path $run.FullName rules.txt
$env:CRABGEN_CREATURES = Join-Path $run.FullName creatures.nbt
$env:CRABGEN_PILOTS = Join-Path $run.FullName pilot.bin
python test/vanilla/population_inputs.py $env:CRABGEN_PILOTS
if ($LASTEXITCODE -ne 0) { throw "Pilot extraction failed" }
cargo test --locked --release -j 3 -p crabgen-java-26-4 -p crabgen-app --lib -- --include-ignored population_rules:: save::creatures::
```

[PopulationRuleVectors.java](../../test/vanilla/PopulationRuleVectors.java)
reads the sound registry order and asks the stock game for land
pathfinding, collision shape emptiness and fullness, liquid status and
per-type ground and empty-spawn masks. The measured SHA-256 of
`rules.txt` was `eed8a156181548c4e1e319ec07935886df2405d933b798a77a00a2cb7d2c18df`.

[The Python extractor](../../test/vanilla/population_inputs.py) reads the
stopped worlds, including final block and biome state, sky and block
lighting and separate saved creatures. The Rust tests recompute heightmaps
and population from those inputs. No stock spawn decisions are supplied.
Keep all generated fixtures private under the ignored run directory.

| Seed | Center in blocks | Chunks | Initial creatures |
| --- | --- | ---: | ---: |
| 12345 | (16384, 16384) | 1,024 | 92 |
| 0 | (0, 0) | 1,024 | 195 |

All 287 placements matched type, position, yaw, age, handedness,
binary64 bonus, variant, sound, dye or rabbit color and held item.
The save test also encoded and decoded the resulting NBT. All 287
creature compounds matched the stopped saves after excluding UUIDs
and normalizing the two constructor timers. The test separately checks
stable per-record UUIDs, uniqueness and the legal timer ranges. These
comparisons isolate population from earlier terrain generation.

[CreatureVectors.java](../../test/vanilla/CreatureVectors.java) creates a
private game test level and calls stock chunk generation finalization
without starting the tick loop. Each of the ten additional species gets
64 groups of four successful requests in snowy plains, plains or desert.
The controlled groups bypass the earlier placement checks, including
whether the species could spawn in that biome. Every group starts with
a seeded region stream. Every member starts with a separate seeded
private stream immediately before finalization.

[The group comparison](../../crates/crabgen-app/src/save/creatures/tests/groups.rs) matched
the next region long for all 640 groups, the next private long for all
2,560 members and all 2,560 reloaded NBT compounds. It supplies the
reference UUID and sorts only the attribute list by ID because JVM
attribute map iteration order can vary. Coverage includes all five llama
strengths, 35 horse color and marking combinations, eight screaming goats,
30 goats missing one horn, 23 weak pandas and 13 lazy pandas. This check
isolates finalization and storage. The frozen pilots remain the evidence
for the full placement loop using real terrain and light inputs.
