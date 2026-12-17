# Overlapping decoration neighborhoods

The [feature context](../../versions/java-26-4/src/neighborhood.rs) connects
carved normal Overworld [terrain](terrain-26.4.md) to the [placed feature
chains](decoration.md). It gives successive calls access to the same mutable
block states and heightmaps. The first diagnostic runs only [ores](ores.md).
The second interleaves them with [disks and springs](deposits.md). A third
adds [top-layer freezing](freeze.md). The fourth adds [lava lakes](lake.md) and
[nested](branches.md) ice-cave ore sequences. The fifth adds
[geodes](geode.md), [magma](magma.md) and direct [simple blocks](simple-blocks.md).
The first square trial adds direct [block columns](columns.md), blue ice and
[icebergs](icebergs.md). The second adds [monster rooms](rooms.md).
Later trials add structures, vegetation, caves and the full set of features
selected by the pilot biomes. The results are intermediate chunks. They
cannot be marked complete or compared directly to a finished save.

## Lifetime and ordering

1. Create `Features::new(&pack, &terrain)` once per seeded normal Overworld.
2. Transfer each fresh carved chunk into `features.prepare(chunk)` exactly
   once. This primes the four live [heightmaps](heightmaps.md) and retains
   the separate world-generation surface and ocean floor snapshots. The
   latter two must survive later changes unchanged.
3. For each center, gather exclusive references to the 3 × 3 neighborhood,
   X increasing fastest from the northwest corner. Select
   `features.diagnostic(chunks, pass)` with one fixed `Pass` for the trial.
   `features.ores_only` and `features.with_deposits` are shortcuts for
   `Pass::Ores` and `Pass::Deposits`. Use `Pass::Freeze` for the third trial,
   `Pass::Lakes` for the fourth, `Pass::Plants` for the fifth and `Pass::Ocean`
   for the first square. Select `Pass::Rooms` for the second square.
   The schedule uses the union of all nine biome palettes. Biome reads clamp
   Y at the build limits, block reads outside build height return void air,
   and missing horizontal inputs are errors. Receivers of cross-chunk writes
   keep the new states for subsequent calls, including before their own turn.
4. A replacement updates only the affected column. Each live height remains
   unchanged when the predicate is unaffected. A new top moves the height
   directly. Removing the top triggers a downward search. The
   [edit tests](../../crates/crabgen-worldgen/src/heightmaps/tests.rs) compare
   each transition with priming the full volume again.
5. The [pending lists](../../versions/java-26-4/src/neighborhood/pending.rs)
   start with terrain flags ordered by increasing X, increasing Z and
   descending Y. Preserve repeats from explicit feature requests and
   [region writes](postprocess.md) in submission order. Group them by
   vertical section for persistence. Queue the first fluid tick per position
   and type. Block ticks use a separate queue with the same first-request
   rule, keyed by the default state of the requested block type. This
   queue accepts positions above the build ceiling. A newly scheduled
   protochunk tick has a stored delay of zero. Keep the original delay
   in the feature-level callbacks and apply the conversion in the queue.
   No simulation runs here.
6. The caller orders conflicting windows deterministically. Never share
   writable buffers across workers. Reject a failed working set before
   exposing it to another stage. Publication and recovery are separate work.

The selected center order below is explicit test input. It does not establish
that vanilla server scheduling always produces that order. Keep the surrounding
rows when moving to the next group of centers. Lighting requires another
one-chunk halo of **finished** neighbors.

## Differential test

[NeighborhoodVectors.java](../../test/vanilla/NeighborhoodVectors.java)
constructs real carved terrain through the stock generator and feeds native
protochunks to the stock feature placer. A minimal world adapter supplies
reads from those chunks. Each 4 × 4 input includes a 2 × 2 square of centers
and a one-chunk halo on all sides. Process centers west to east, then north
to south. All placements share the same sixteen chunks within one case.

| Seed | Northwest center chunk | Ore slots | Successful slots | Random draws |
|---:|---|---:|---:|---:|
| 12345 | (1023, 1023) | 120 | 73 | 16,903 |
| 0 | (−1, −1) | 100 | 75 | 18,852 |
| 12345 | (4449, 7185) | 120 | 74 | 17,797 |
| −1 | (0, −1) | 100 | 72 | 15,821 |

The [Rust replay](../../versions/java-26-4/src/neighborhood/tests.rs)
matched all 440 slot indices, success flags and draw counts. All 6,291,456
state IDs and 98,304 heights across the six maps agreed, including outside
the center square. The first two cases cross four region boundaries.
Comparison uses exact values and checks for trailing bytes.

The second run started again from carved terrain. All 520 slots and the
same number of states and heights matched in this mode. The comparison
also matched every packed postprocessing position in section order, plus
tick type, position, delay and priority. All three ticks had zero delay and
normal priority. Two independent stock runs produced identical bytes.

| Seed | Northwest center | Slots | Successes | Draws | Marks | Fluid ticks |
|---:|---|---:|---:|---:|---:|---|
| 12345 | (1023, 1023) | 140 | 81 | 17,658 | 486 | 1 water |
| 0 | (−1, −1) | 120 | 81 | 19,599 | 745 | 1 water |
| 12345 | (4449, 7185) | 140 | 74 | 18,550 | 464 | None |
| −1 | (0, −1) | 120 | 74 | 16,581 | 472 | 1 lava |

The `--freeze` trial repeats the first four areas and adds seed 172 at
(7, −8) and seed 12345 at (534, 1638), (1693, 3635) and (−8972, 1849).
These include snowy beach, grove, frozen peaks and taiga surfaces. At this
stage block light is zero. The comparison matched all 1,082 slots (687
successful), 177,491 draws in total, 12,582,912 states, 196,608 heights,
2,650 postprocessing marks and seven ticks (six water, one lava) over 128
chunks. This checks the composed subset. Plants and structure writes may
still change the inputs at the freezing step in a complete pass.

The `--lakes` trial uses the four original samples and four more with
seed 12345. The first two, (−11305, 4147) and (−700, −7022), exercise ice
caves. The next two, (480, −463) and (−349, −332), include surface and
underground lake attempts. Stock and Rust agreed on all 1,400 slots
(721 successes), 177,117 random draws, 12,582,912 blocks, 196,608 heights,
11,139 marks, 421 cave-air ticks and six fluid ticks. The 13 composite ore
features use the [selector graph](branches.md) and the same mutable random
stream for the first vein and the conditional second vein.

The `--plants` pass retains the four original samples. Four additional
seed 12345 areas start at (4, 13), (−353, −336), (−21, −4) and (480, −463).
The first three include geodes. Compare the regional random source
separately from each slot's counted stream. Initialize it once per center
at the chunk world position, even when writing to neighboring chunks.
Direct simple blocks are enabled, while selectors containing plants or
trees remain outside this trial.

The 128 chunks agreed on 1,574 slots with 729 successes and 212,733 draws,
all 12,582,912 states and 196,608 heights, 8,253 ordered marks, 216 block
ticks and 112 fluid ticks. The [simple-block probe](simple-blocks.md) also
examines the shared region stream directly.

## A 512 × 512 block square

The `--square` replay uses seed 12345 and chunk coordinates 1008 through
1039 on both axes. Give each interior chunk all eight neighboring centers
by processing a 34 × 34 square of centers (1007 through 1040). Carve one
more chunk around those centers for their reads and writes, giving a 36 ×
36 input. This covers direct writes from adjacent centers. Longer chains
of changes can propagate from outside this finite test area.

Java retains all 1,296 chunks. Rust `Features::diagnostic_row` takes
three rows in north-to-south order, X fastest within each row. It runs
the inner 34 centers in the middle row west to east. Compare and release
the northern row immediately, leaving the other two rows available for
the next call. This caps live terrain at 108 chunks. After processing the
last centers compare both remaining rows. The stream encodes each center
row followed by the row of retired chunks. There is no seed or position
header in this fixed case.

Under this ordering the comparison matched the following amounts exactly
on Windows x86-64 with JDK 25, without game ticks.

| Field | Compared |
| --- | ---: |
| Selected feature slots | 69,463 across 78 distinct step and index pairs |
| Successful placements at slot level | 26,950 |
| Counted draws | 12,176,652 |
| State IDs | 127,401,984 |
| Heights | 1,990,656 |
| Ordered postprocessing marks | 128,651 |
| Block ticks | 2,173 cave air |
| Fluid ticks | 521 water and 98 lava |

A single last-bit difference in the platform cosine changed the output
at block (16540, 60, 16108) despite matching draw counts in the first
row. The [iceberg regression](icebergs.md) covers this and a second
rotation that changed draw order. Compare all states, even with identical
slot summaries. This subset still omits trees, monster rooms, lichen and
other features. It is a controlled composition test, separate from
[stopped-save comparisons](vanilla-26.4.md).

## Adding rooms to the square

The `--rooms` trial repeats the square from fresh terrain, adding both
[monster room placements](rooms.md). Rust matched all 71,775 slots,
26,969 successes, 12,259,085 draws and all states, heights, ordered marks
and ticks. Each chunk now ends with an int count and length-prefixed
uncompressed NBT records (int byte size). Match by position, require
unique positions and compare every field and tag type.

The 1,296 chunks contained 33 chests and 21 spawners. In the 32 × 32
interior, all 43 records matched both frozen saves after accounting for
the full-chunk `keepPacked` flag. Each save also had two more rooms, four
additional records total. Both rooms are near corridors owned by the
mineshaft at chunk (1036, 1016). This trial has structures disabled.

## Interleaving mineshafts

For `--mines`, retain the room selection and add only normal and mesa
[mineshaft placement](mineshaft-blocks.md). Build a [structure tile](structure-inputs.md)
for the 34 × 34 centers and their eight-chunk owner halo. The Java probe
generates the mineshaft set directly. Rust uses the ordinary full tile and
queries only the corresponding linked starts. Both runs retain the initial
carved terrain without other structure density influences.

Construct one `StructurePass` and reuse it in `Features::row_with_structures`
across the tile. Visit each structure before placed features of the same
step. Keep the ordered owner references from `Tile::linked`, a shared slot
stream and corridor spawner flags. Each structure record sets bit 7 of the
step byte. Its boolean reports whether any starts intersected the target.
After the block entity payloads, the transcript adds a cart count (int)
and, per cart, three ints for its rail position and one signed long for
the loot seed. The [Java adapter](../../test/vanilla/NeighborhoodStructures.java)
uses an isolated game test level to construct minecarts without game ticks.

The native comparison matched all 74,087 slots including 2,312 structure
slots, 337 with a linked start. The combined trial had 27,321 true results
and 12,306,283 draws. All states, heights, 131,139 marks, 2,173 block ticks,
525 water ticks, 108 lava ticks, 65 block entity records and 22 carts
agreed under this traversal.

In the 32 × 32 interior, adding mineshafts reproduces all four previously
missing dungeon records. All 47 dungeon records agree with both frozen
saves. Including the five cave spider spawners, 50 of 52 records agree
with trial 02 and 51 of 52 with trial 03. The fixed order places spawners
at different positions within some corridors. The frozen trials disagree
with each other for all three affected corridors. Preserve each discrepancy.
Cart comparison here covers positions and loot seeds, excluding UUIDs and
other fields outside the generation request.

## Vegetation in both squares

The `--vegetation` and `--vegetation-zero` modes add all seven pilot
[tree placements](trees.md), [multiface growth](multiface.md), forest
flowers and both seagrass selectors. These runs still include only
mineshaft structure placement. The second mode covers chunks −16 through
15 on both axes, with centers from −17 through 16 and input from −18
through 17. Both use the same north-to-south, west-to-east traversal.

Rust matched every field in the combined transcripts, including
127,401,984 states and 1,990,656 heights per square with its borders.

| Quantity | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Slots including structure slots | 76,629 | 60,136 |
| True results | 28,422 | 26,808 |
| Counted draws | 12,845,138 | 10,532,540 |
| Ordered marks | 134,125 | 74,686 |
| Block ticks | 72,738 | 227,525 |
| Water and lava ticks | 539 and 108 | 296 and 142 |
| Block entity records | 65 | 103 |
| Chest minecarts | 22 | 20 |

The second area includes six nests containing 16 bees. The first replay
failed because it retained the leaf tick delay of one. Java
`ProtoChunkTicks.schedule` stores zero even when a feature supplied a
different trigger time. Two further differences involved trees replacing
the upper halves of a large fern and a lilac. The exposed surviving half
must receive the corresponding shape update.

## Adding cave vegetation and speleothems

`--caves` and `--caves-zero` use the same two areas, order, mineshafts and
data format as the vegetation trials. Add [crevasses, icicles, dripstone
and sulfur spikes](ice-caves.md), [lush cave patches and azalea
roots](lush.md) and [hanging vines](multiface.md). Nested features run on
the original stream against the current blocks. Sulfur pools and rooted
sulfur springs remain excluded in this pass.

Both comparisons passed on all recorded fields. The areas contained
94 and 65 distinct feature slots respectively, plus two mineshaft slots.
Rust checked every state, height, tick, mark, block entity and cart
against the corresponding Java record.

| Quantity | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Slots including structure slots | 79,900 | 60,454 |
| True results | 29,029 | 26,821 |
| Counted draws | 14,315,918 | 11,538,693 |
| Ordered marks | 134,105 | 74,686 |
| Block ticks | 72,738 | 227,525 |
| Water and lava ticks | 545 and 108 | 296 and 142 |

## Unfiltered biome feature replay

Use `Pass::AllFeatures` to require a handler for every selected feature.
An unsupported root reports its configured name and target chunk. A
missing nested handler identifies its exact inline path. Discard mutated
chunks on any failure. Pick the structure families separately.
`StructurePass::new(&pack, &terrain, &tile)?.with_monuments(&pack, &terrain)?`
selects mineshafts and monuments. It retains the mineshaft flags and
queues water updates, carts and elder guardian requests in the receiving
chunks. A structure slot succeeds when the target references a start.

The `--pilot` and `--pilot-zero` reference runs remove the feature filter,
including the [sulfur pool](lake.md) sequence and rooted sulfur springs.
The stock generator and Rust both use carved terrain without structure
density adjustments, and the same order as the cave trials. All 1,156
centers in each run matched. Each comparison also covers every block state
and all six heightmaps of the 1,296 input chunks after all neighboring
placements, the ordered postprocessing and tick queues, block entity NBT
by position and the two types of entity spawn request.

| Quantity | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Distinct feature slots | 96 | 67 |
| Distinct structure slots | 3 | 3 |
| Slots executed | 81,164 | 61,928 |
| True results | 29,057 | 26,828 |
| Counted draws | 14,358,938 | 11,664,789 |
| Ordered marks | 133,783 | 77,200 |
| Block ticks | 72,738 | 228,358 |
| Water and lava ticks | 35,721 and 108 | 296 and 142 |
| Block entity records | 65 | 108 |
| Chest minecarts | 22 | 20 |
| Elder guardians | 6 | 0 |

The second square includes five potent sulfur records and six nests with
16 bees. Neither square establishes coverage of all Overworld features.
Other structures, their terrain adjustments, population, lighting and
full save promotion require separate checks.

### Sulfur spring selection

The root system delegates its selected child to the nested feature
graph. Each sequence places its tuff scatter before choosing one of the
[ten templates](template-blocks.md) and its rotation. Rotate the negative
half-width and half-depth offsets about the zero pivot to center the
template. Submit shape and tick effects immediately.

`--springs` forces 256 calls to the configured sulfur spring selector
using streams 0 through 255 at the four corners of chunk (−1, −1), with
heights −40 to 260. The nine chunks remain live across calls. All four
weight groups were reached. Success and draw count for each invocation,
final states, heightmaps, marks, ticks and block entity records matched.
The stream starts with 256 boolean and int pairs, followed by nine chunks
in the mineshaft format with empty cart lists.

## Reproduction

Use the [verified cache with reports](version-data.md) and the local
[frozen pilot](testing.md) with JDK 25. From PowerShell 7 in the repository
root run

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/neighborhood-dev/$(New-Guid)"
$probes = @("test/vanilla/NeighborhoodVectors.java", "test/vanilla/NeighborhoodStructures.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors ore.bin
    if ($LASTEXITCODE) { throw "Stock ore placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors deposits.bin --deposits
    if ($LASTEXITCODE) { throw "Stock deposit placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors freeze.bin --freeze
    if ($LASTEXITCODE) { throw "Stock freezing pass failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors lakes.bin --lakes
    if ($LASTEXITCODE) { throw "Stock lake placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors plants.bin --plants
    if ($LASTEXITCODE) { throw "Stock plant placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors ocean.bin --square
    if ($LASTEXITCODE) { throw "Stock square failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors rooms.bin --rooms
    if ($LASTEXITCODE) { throw "Stock room square failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors mines.bin --mines
    if ($LASTEXITCODE) { throw "Stock mineshaft square failed" }
    foreach ($name in 'vegetation','vegetation-zero','caves','caves-zero','pilot','pilot-zero','springs') {
        & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors "$name.bin" "--$name"
        if ($LASTEXITCODE) { throw "Stock $name square failed" }
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NEIGHBORHOODS = Join-Path $run.FullName ore.bin
$env:CRABGEN_DEPOSIT_NEIGHBORHOODS = Join-Path $run.FullName deposits.bin
$env:CRABGEN_FREEZE_NEIGHBORHOODS = Join-Path $run.FullName freeze.bin
$env:CRABGEN_LAKE_NEIGHBORHOODS = Join-Path $run.FullName lakes.bin
$env:CRABGEN_PLANT_NEIGHBORHOODS = Join-Path $run.FullName plants.bin
$env:CRABGEN_FEATURE_SQUARE = Join-Path $run.FullName ocean.bin
$env:CRABGEN_ROOM_SQUARE = Join-Path $run.FullName rooms.bin
$env:CRABGEN_MINE_SQUARE = Join-Path $run.FullName mines.bin
$env:CRABGEN_VEGETATION_SQUARE = Join-Path $run.FullName vegetation.bin
$env:CRABGEN_VEGETATION_ZERO = Join-Path $run.FullName vegetation-zero.bin
$env:CRABGEN_CAVE_SQUARE = Join-Path $run.FullName caves.bin
$env:CRABGEN_CAVE_ZERO = Join-Path $run.FullName caves-zero.bin
$env:CRABGEN_PILOT_SQUARE = Join-Path $run.FullName pilot.bin
$env:CRABGEN_PILOT_ZERO = Join-Path $run.FullName pilot-zero.bin
$env:CRABGEN_SPRINGS = Join-Path $run.FullName springs.bin
cargo test -p crabgen-java-26-4 --locked --release --lib neighborhood:: -- --include-ignored --nocapture --test-threads=2
```

For a separate comparison with both stopped full saves, run
[check_rooms.py](../../test/vanilla/check_rooms.py) in the same session.
This diagnostic lists all differences and verifies that full-chunk block
entities have a zero byte for `keepPacked`. It compares the remaining
typed fields by position. It requires the local Python test environment.

```powershell
$worlds = @('test/runs/pilot/02-frozen/world', 'test/runs/pilot/03-frozen/world')
.\.venv\Scripts\python.exe test/vanilla/check_rooms.py $env:CRABGEN_ROOM_SQUARE @worlds
.\.venv\Scripts\python.exe test/vanilla/check_rooms.py $env:CRABGEN_MINE_SQUARE --mines @worlds
```

The binary transcript uses Java big-endian values. Each small case starts with the
64-bit seed and two 32-bit chunk coordinates. The four center streams encode
step (byte), index (short), success (boolean) and draw count (int) with
0xff as a step terminator. Each of the sixteen chunks then supplies 98,304
unsigned state shorts in X, Z, Y order followed by six arrays of 256 signed
height shorts. Both horizontal traversals use X fastest.
With any optional pass, each chunk continues with 24 lists from bottom to top.
Each list has an int count followed by packed position shorts (local X, Y,
Z in the low, middle and high nibbles). With `--lakes`, `--plants` or a square trial,
an int block count precedes block tick
records, each an unsigned default state short and five ints for X, Y, Z,
delay and priority. An int fluid count precedes the
tick records, each a lava flag and five ints for X, Y, Z, delay and priority.

## Normal Overworld feature coverage

The [dispatcher](../../versions/java-26-4/src/neighborhood/dispatch.rs)
binds all 197 placed biome features to 148 distinct configured roots in
the verified 26.4 normal Overworld. Including settlement and ancient city
pools, the [branch graph](branches.md) has 306 configured nodes, 189
nested placements and 243 terminals. The inventory test checks the
handler for every terminal, including named features that can also
appear as roots. The no-op branch in the coral overlay returns true
without writing or advancing the stream.

The coverage includes [coral shapes](corals.md), [desert wells](scattered-blocks.md),
[fossils](fossils.md), [trees and bamboo](trees.md), [sculk](multiface.md#sculk-patches)
and [surface outcrops](../../versions/java-26-4/src/outcrops.rs).
This is a routing check. A handler can still fail or produce a different
result on a particular input. Keep comparing [stopped saves](decorated.md)
and record the first uncaught case.

### Reproduce forest rock and ice spike placement

With the [verified reports](version-data.md) and a stock pilot trial
available, run the following in PowerShell from the repository root.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/outcrop-dev/$(New-Guid)"
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -cp $cp -d $run.FullName test/vanilla/TerrainVectors.java test/vanilla/DecorationVectors.java test/vanilla/OutcropVectors.java
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" OutcropVectors outcrops.txt
    if ($LASTEXITCODE) { throw "Outcrop probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_OUTCROPS = Join-Path $run.FullName outcrops.txt
cargo test --release --locked -p crabgen-java-26-4 --lib -j 3 -- --include-ignored outcrops:: overworld_dispatch_inventory
```

The [stock probe](../../test/vanilla/OutcropVectors.java) checks six
ground types, including obstructed grass, packed ice and open air.
It varies build limits and the Y = 50 cutoff of the descending ice
columns. A forest rock descends until a matching substrate lies below
it. Each of three lobes consumes six bounded draws, including the
last center displacement. An ice spike stops at the first non-air
block and requires snow. Its upper and mirrored writes share one
edge draw. Replay checks success, ordered in-height writes, draw
counts and the next long.

| Configured feature | Attempts | Successes | Writes | Draws |
| --- | ---: | ---: | ---: | ---: |
| Forest rock | 768 | 464 | 7,045 | 8,352 |
| Ice spike | 768 | 384 | 112,033 | 39,692 |
