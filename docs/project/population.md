# Initial creature population in Java Edition 26.4

[Population](../../versions/java-26-4/src/population.rs) runs the
initial creature selection and placement loop for one finished
Overworld chunk. This generation pass runs once. Gameplay spawning,
despawning and tick simulation are outside its scope.

## Integration and scope

Compile `Population::load(&data)` once from the verified cache.
Call `population.populate(world, seed, [chunk_x, chunk_z])` with
a live `PopulationWorld`. The callback positions are absolute block
coordinates. A failure propagates immediately. Earlier additions may
already be visible, so roll back the affected working set before retrying.

The engine owns the counted selection stream, reads the current biome
and heightmap and computes each placement candidate. The caller provides
the spawn-mobs game rule and land pathfinding test. Two ordered callbacks
separate species checks and creation from final admission.

| Callback or outcome | Caller responsibilities | Effect on selection stream |
| --- | --- | --- |
| `screen(candidate)` returning `Blocked` | Reject the initial block position or world border. | Walk before trying again. |
| `screen(candidate)` returning `Retry` | Reject the collision bounds, a placement rule or entity creation. | Retry at the same column without a walk. |
| `screen(candidate)` returning `Ready` | The initial checks and creation succeeded. | Draw one float and multiply by 360 for yaw. |
| `spawn(request)` | Apply final mob checks, initialize group-specific data, then add the accepted mob and passengers. | Walk after either result, even on the last success. |

Each `Candidate` includes the group number, creature, size, original
anchor, zero-based member and attempt, number of earlier accepted members,
and draw count. Reset group-specific state on a new group index. The
original block position, floating-point position, rule block and collision
bounds serve different checks. The final `Inhabitant` adds the requested
yaw before entity rotation normalization. Returning an error is reserved
for an unavailable or failed operation. An ordinary rejected attempt
returns a screening outcome or `false`.

## Selection and movement

1. Use `WorldgenRandom<LegacyRandom>`. Seed it with the decoration seed
   recipe at the chunk's minimum block X/Z. Those four initial draws are
   included in the summary. The separate feature stream does not carry
   over into this phase.
2. Read the normal Overworld biome environment attributes at minimum
   X/Z and Y = 319. All 57 biomes use the overlay modifier for natural
   mob spawns. Forty supply a creature list, with 171 weighted entries
   and 19 distinct types in total. Keep declaration order and duplicates.
   With spawning disabled or an empty list, skip all chance tests.
3. Draw a float and continue while it is below the creature generation
   probability. The default is 0.1. Five biomes override it. Select one
   weighted entry, sample its fixed or uniform group size and choose two
   bounded offsets in [0, 16) for the initial column.
4. Attempt each member up to four times. Parrots use `MOTION_BLOCKING`.
   The other species use `MOTION_BLOCKING_NO_LEAVES`. For on-ground
   placements lower the position by one if the block below is pathfindable
   on land. Foxes and pandas bypass this adjustment.
5. Clamp X/Z to stay a **full** entity width from the chunk boundaries.
   The center uses integer X/Z before clamping. Collision bounds extend
   a **half** width on each side and the full spawn height upwards. The
   placement rule sees the floor of the clamped position. The initial
   position check sees the original adjusted block.
6. When a walk is required, draw two bounded integers in [0, 5) for each
   horizontal axis and use their difference. If the target leaves the
   chunk, reroll both offsets relative to the group's original anchor.
   The next member starts from the resulting column.

## Sources of randomness

The group and yaw stream is reproducible given the callback outcomes.
Stock placement checks and entity initialization also access the level
and region. A fresh region source uses `minecraft:worldgen_region_random`
at the chunk's minimum block X/Z and Y = 0. The existing
[region random initializer](../../versions/java-26-4/src/simple_blocks.rs)
produces that source. Keep it separate from the legacy stream. A call to
a method on the region source may itself consume several draws.

The base entity constructor also creates a random source with a
runtime-generated unique seed and uses it for the entity UUID. Two
independent JVM runs produced identical ordered placement transcripts
and different UUID digests. Compare these fields independently when
adding persistence. The engine leaves UUID policy, entity-specific
variants and saved entity payloads to the caller.

## Reproduce the comparison

Use PowerShell 7, JDK 25 and a [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep `$run` and `$cp`. Start from the repository root. Each probe
starts a dedicated `GameTestServer` under the ignored run directory.
It initializes a level for entity creation and closes it without entering
the server tick loop. Use fresh transcript names.

```powershell
$probe = (Resolve-Path test/vanilla/PopulationVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $probe
    if ($LASTEXITCODE -ne 0) { throw "Population probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    foreach ($file in 'first.txt','second.txt') {
        & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes PopulationVectors $file
        if ($LASTEXITCODE -ne 0) { throw "Population probe failed" }
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
        if ($hash -ne '841dbdd3598e85296cafd5b440c4435de8a1cafc0b79b3a33684fe7706c38acf') {
            throw "Unexpected population transcript $hash"
        }
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_POPULATION = Join-Path $run.FullName first.txt
cargo test --locked --release -p crabgen-java-26-4 --lib population:: -- --include-ignored
```

[PopulationVectors.java](../../test/vanilla/PopulationVectors.java)
uses stock `NaturalSpawner.spawnMobsForChunkGeneration` with controlled
biomes, substrates, light and collision results. It runs 128 cases per
biome, adds two targeted cases for each type and finishes with spawning
disabled. The extra trials select seeds and coordinates to exercise rare
entries. The measured frequencies do not estimate natural abundance.

The [Rust replay](../../versions/java-26-4/src/population/tests/replay.rs)
uses the recorded screening decisions and final admission results as
inputs. It checks every profile and weight, selected group and count,
initial column, heightmap, adjusted block, observed collision bounds,
requested yaw bits, successful position, counted draws and subsequent
signed long. For trials without region calls it verifies the independent
region source's next long too.

| Measurement | Result |
| --- | ---: |
| Chunk trials | 7,335 |
| Selected groups | 580 |
| Requested members | 1,974 |
| Placement attempts | 6,210 |
| Initially blocked | 1,152 |
| Collision, rule or creation retries | 3,656 |
| Final inhabitant requests | 1,402 |
| Added entities | 562 |
| Counted legacy draws | 50,986 |
| Calls into the separate region source | 2,500 |

All 19 species reached successful admission on the controlled fixtures.
The two Windows x86-64 OpenJDK 25.0.1 runs printed UUID digests beginning
`eab365` and `29f9c1`. Those digests appear in the console only.
The callback replay checks control flow and placement arithmetic.
Live terrain decisions and serialized inhabitants require separate
comparisons.

## Border and difficulty during initial population

Skip this pass when `minecraft:spawn_mobs` is false. The stock
`NaturalSpawner` checks the rule before reading the environment or
rolling a group. The rule does not switch off structure residents.

For enabled spawning on lit terrain, call
`Rules::plan_with_border(terrain, chunk, light, &contains)`. The
callback receives the original integer X/Z before width clamping.
The border includes its lower edges and excludes its upper edges.
The default `Rules::plan` uses the stock range of −29,999,984 through
29,999,983 on both axes. An invalid on-ground position consumes a walk
before retry. Fox and panda placement is unrestricted and skips this
border check. Filtering the finished list by entity position would
change the random sequence and lose valid residents.

For the boundary comparison, repeat the classpath setup above and run
the optional probe mode.

```powershell
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -d . -cp $cp $probe
    & "$env:JAVA_HOME/bin/java" -Xmx1g -XX:ActiveProcessorCount=2 -cp ".;$cp" PopulationVectors borders.txt borders
} finally {
    Pop-Location
}
$env:CRABGEN_POPULATION_BORDERS = Join-Path $run.FullName borders.txt
cargo test --locked --release -p crabgen-java-26-4 --lib population_rules::tests::borders -- --ignored
```

The 384 cases cover plains, taiga and bamboo jungle on grass. Each
chunk sees four borders, including fractional edges and an entirely
excluded chunk. All four difficulty levels gave identical attempts,
accepted positions and subsequent random draws on these cases. The
Rust comparison matched 2,935 attempts and 841 accepted inhabitants,
including 41 foxes and 56 pandas outside the border. The stock transcript
SHA-256 is `ea92151dd4f14b2500e858097b0e14164ce50bd0977563c518eca5de8126af6d`.
