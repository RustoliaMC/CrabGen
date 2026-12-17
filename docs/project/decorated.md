# Decorated Overworld save trials

[Trial](../../crates/crabgen-app/src/decorated.rs) assembles terrain, structure density,
decoration, lighting, heightmaps, pending work, block entities, points
of interest, structure mobs and creature groups from a verified 26.4 cache.
It takes no vanilla save as input. The [example](../../examples/decorated_world.rs)
writes fresh private fixtures only. A `minecraft:full` status in these
trials deliberately exercises the full record reader. It does not certify
a finished generator.

## Work and ordering

The target is limited to 32 chunks per axis. For a 32 × 32 target,
prepare a 38 × 38 grid. Each lighting task reads the final blocks in its
3 × 3 window. For the [direct generation footprint](chunk-dependencies.md)
the first ring also completes decoration, the second receives its writes
and the third supplies unzoomed biome data. With structures enabled, prepare
another eight chunks of possible owners on each side. Apply fresh density
adjustments to all 1,444 carved chunks. Run 1,156 decoration centers with
X in the outer loop and Z increasing in the inner loop,
using [all reached features](neighborhood.md#unfiltered-biome-feature-replay).
Abort on any unhandled feature. Record the set of referenced structures
without placement routines separately.

The [scheduler](scheduler.md) runs terrain, then lighting and encoding in
two parallel phases with the same worker budget. A single ordered sweep
between them owns overlapping placements. Workers never publish files.
The coordinator restores sequence order before each barrier and delivers
the selected records in [region traversal order](scheduler.md).
Cancellation discards the in-memory trial. The pool reserves up to 8 MiB
per task. The area retains 1,444 five-byte-per-cell terrain buffers
(about 677 MiB combined), heightmaps, metadata and final NBT separately.
This bounded experiment is unsuitable for arbitrarily large areas.

The trial preserves every ordered postprocessing request for stock
activation. It records full [terrain](complete-records.md) and
[POI](poi.md) data, [mineshaft carts and elder guardians](entities.md).
It uses stable UUIDs and a fixed test spawn at Y 128 above the center.
The trial reports missing structure families. By default the example
also writes the three [supporting rings](#preserving-neighbor-work).
Use `--targets-only` as a control without those partial records. Fresh
neighbor placement can change blocks in the supplied square.

## Reproduction

Use the [verified cache including reports](version-data.md), the local
[stopped trials and Python environment](testing.md) and JDK 25.
Run these commands from the repository root.

```sh
cargo run --release --locked --example decorated_world -- test/runs/data-dev/26.4 --structures --threads 4
cargo run --release --locked --example decorated_world -- test/runs/data-dev/26.4 --structures --threads 1
cargo run --release --locked --example decorated_world -- test/runs/data-dev/26.4 --structures --threads 4 --zero
```

The program prints a new world path under `test/runs/decorated-dev`
after verifying all requested records. Use the printed paths as
`FOUR`, `ONE` and `ZERO` below. Omitting `--structures` also omits
structure density and needs a matching reference.

```sh
python test/vanilla/check_decorated.py FOUR ONE --exact
python test/vanilla/check_decorated.py FOUR test/runs/pilot/02-frozen/world
python test/vanilla/check_decorated.py ZERO test/runs/zero-origin/01-frozen/world
```

The [checker](../../test/vanilla/check_decorated.py) decodes every
selected chunk and emits a new private JSON report with per-field
counts, transitions, coordinates and example states. Only use
`--accept-eula` if you accept the [Minecraft EULA](https://www.minecraft.net/eula).
The following command compares the inputs first and starts Java twice
on a disposable copy. It checks the JAR digest and seed, freezes gameplay,
loads four batches of 256 chunks and one adjacent chunk, flushes and
stops. It checks logs, settings, full status, lighting and all 1,024
distinct inhabited-time counters on both loads. Omit `--witness` for an
unmodified copy. The counters intentionally differ from the source.

```sh
python test/vanilla/check_decorated.py FOUR ONE --exact --accept-eula --witness
```

## Preserving neighbor work

The original neighbor trials below retained two rings of initialized
light and one of terrain. The current 32 × 32 pipeline emits one ring of
132 records at `minecraft:initialize_light` and 140 at `minecraft:terrain`.
The terrain records retain
neighbor writes, the pre-zoom biome palettes and existing generation
heightmaps. Both stages save all six heightmaps, ordered marks, queued
ticks, starts and references. Protochunks embed their resident entities,
omit the full-chunk packing flag and have no completed light tag. POI data
remains in its own store. An additional 148 noise-biome and 1,472 start-only
records cover the outer rings. The checker verifies all eleven rings before
starting vanilla and preserves the partial records when adding counters.

To reproduce the control, use the four-worker command above with
`--targets-only`. Name its resulting path `CONTROL`. Check the same
selected chunks before activation and reload each configuration independently.

```sh
python test/vanilla/check_decorated.py FOUR CONTROL --exact --accept-eula --witness
python test/vanilla/check_decorated.py CONTROL FOUR --exact --accept-eula --witness
```

All 1,024 targets decoded identically offline. On the first frozen stock
load of seed 12345, retaining 420 support records reduced the number of
changed blocks from 7,350 to 5,462. The andesite, granite and diorite
replacements disappeared. All 5,194 bubble column changes remained.
Other changes included fence connections and flowing water. Lighting,
structure data, block entities and scheduled work still changed on load.
This test covers continuation of an isolated fixture. It does not
establish safe edits of arbitrary pre-existing worlds.

## Adding structures and live creature groups

The integrated trial now interleaves [igloos](template-blocks.md),
[shipwrecks and both ocean ruin families](marine-blocks.md),
[ruined portals](ruined-portal-blocks.md) and
[trial chambers](trial-blocks.md) with ores, mineshafts and other features.
Apply the resulting [template effects](template-entities.md) immediately
in placement order. Preserve moved piece bounds on the owner chunk.
Only requested, lit centers receive [initial creatures](population-rules.md).
The supporting chunks still require the corresponding vanilla generation
steps. Use the reproduction commands above for current results. Earlier
target-only and neighbor comparisons refer to the preceding implementation.

| Measure | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Executed slots | 96,486 | 75,905 |
| Carts / guardians / template residents | 21 / 6 / 1 | 19 / 0 / 0 |
| Initial creatures | 95 | 182 |
| Occupied terrain / entity / POI slots | 1,024 / 55 / 14 | 1,024 / 73 / 18 |
| Different block states vs first frozen reference | 46,810 | 267,380 |
| Chunks with different blocks | 642 | 816 |
| Different biome cells | 0 | 0 |
| Chunks with different structure metadata | 0 | 1 |
| Chunks with different POI data | 0 | 8 |

Each comparison uses the entire requested 512-block square before loading
Minecraft. The matching biome and structure fields do not establish block
accuracy. Both areas still have differences in lighting, heightmaps,
postprocessing, scheduled work and entities. Snowy villages remain
unplaced in the first area's dependency rings. Abandoned forest and
savanna camps remain unplaced in the second area. The original trials
predate [chicken and zombie nautilus riders](riders.md).

Each block entity list is compared in order. In addition, the checker
compares the entire payload by absolute position. The first area had
197 records on each side. The 195 common positions matched exactly, with
two spawners exclusive to each side. The second had 240 generated and
249 stock records. All 235 shared positions matched. The remaining
differences include chests, nests, a barrel, a campfire and spawners.

On Windows x86-64 all ten region files for seed 12345 were byte-identical
between one and four workers. The corresponding single-run times were
61.99 s and 24.90 s including writing and readback. Seed zero took
24.94 s on four workers. The two stock loads of a marked seed 12345 copy
retained all counters and loaded adjacent terrain. After the second load
5,475 block states differed from the offline fixture. Stock still
executes pending work during activation.

## Integrating villages and abandoned camps

The sweep now dispatches [settlement templates](settlement-blocks.md),
including all 34 referenced [placed features](branches.md) and the
[five pile providers](piles.md). The placement stream continues through
the nested handlers. Unhandled leaves abort the trial. The first
integration handles [camp cushions and block entities](settlement-entities.md)
and rejects other pool residents.

Repeat the runs above with `--structures`. With `--zero`, compare one
and four workers and mark a copy of the four-worker output before loading.
To check the camp by itself, set `CRABGEN_DATA` to the prepared cache
and run the following from the repository root.

```sh
cargo test --release --locked -p crabgen-app --lib camp_dispatch_saves_both_cushions -- --ignored
```

Both 512-block areas now have a handler for every linked structure in
the sweep. This does not cover every possible structure in the Overworld.
The snowy village is outside the first target. That comparison still
has 46,810 differing block states. Seed zero now includes two cushions,
244 block entities and 19 occupied POI slots. The 239 shared block entity
positions agree. Seven POI slots and 265,149 of 100,663,296 blocks differ
from its first frozen reference. Oak and birch foliage dominate. The
only structure metadata difference is a beached shipwreck at chunk (14, 8).
Its template Y and bounds start at 59 here and 58 in that reference.
The second frozen reference also places it at 59.

On Windows x86-64, all twelve seed-zero region files matched byte for
byte with one and four workers. The runs took 62.13 s and 26.33 s
respectively including save and readback. The first and second vanilla
loads of the marked copy preserved all 1,024 target counters and every
one of the 244 block entity payloads by position. Both loads changed
870 blocks from the offline world, including 519 water blocks becoming
bubble columns.

## Snowy village and warm ocean ruin

The expanded sweep handles live village residents, ruined portals and
both ocean ruin families. The [tree catalog](trees.md) covers more forests
and [population rules](population-rules.md) cover 19 initial creature types.
This does not establish their placement in every possible biome.

Generate two new test squares with the [experimental create command](../user-guide/commands.md#create).
The examples assume the repository root and a release binary on PATH.
For each reference use the private [runner](testing.md) with a fresh
destination. Only supply `--accept-eula` if you accept the Minecraft EULA.

```sh
crabgen create test/runs/decorated-dev/cli-03-snow 224 16112 16720 --seed 12345 --spawn-at-center --threads 3 --data test/runs/data-dev/26.4
python test/vanilla/vanilla.py --out test/runs/snow-village --seed 12345 --side 224 --center 16112 16720 --processors 3 --modes frozen --accept-eula
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-03-snow test/runs/snow-village/01-frozen/world --offline-plan test/runs/snow-village/plan.json

crabgen create test/runs/decorated-dev/cli-03-warm 64 -12757728 10322064 --seed 0 --spawn-at-center --threads 3 --data test/runs/data-dev/26.4
python test/vanilla/vanilla.py --out test/runs/warm-ruin --seed 0 --side 64 --center -12757728 10322064 --processors 3 --modes frozen --accept-eula
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-03-warm test/runs/warm-ruin/01-frozen/world --offline-plan test/runs/warm-ruin/plan.json
```

`--offline-plan` checks the version, bundle hash, seed and recomputed
bounds before comparing the two stopped saves. It never starts Java or
modifies a world. It writes an exclusive JSON report under
`test/runs/decorated-dev`. Each case used three workers for Rust and
three JVM processors in a separate frozen run on Windows x86-64.

| Area | Targets | Blocks different | Chunks with different blocks | Exact block entities by position |
| --- | ---: | ---: | ---: | ---: |
| Snowy village and ruined portal | 196 | 7,048 | 94 | 105 of 105 |
| Warm ocean ruin | 16 | 252 | 4 | 6 of 6 |

Both runs matched biome cells, structure metadata, POIs and entity type
counts by chunk. The snowy village had 11 villagers, four cows, three
cats, two sheep and an iron golem. Snow, spruce foliage and ore composition
differed. The warm ruin contained five brushable blocks and a loot chest.
Kelp, seagrass and bubble columns accounted for many of the differences.
With UUIDs removed, seven entity chunks differed in the village area
and one at the warm ruin. Ordered block entity lists, ticks and pending
postprocessing still differ. These checks compare before the Rust save
has been opened by Minecraft.

## Ancient city and deep dark

Seed 12345, 160 × 160 blocks around (6125600, −7312368), covers
chunks 382845 through 382854 by −457028 through −457019. The square
contains an ancient city and a mountain portal. Both unmodified 26.4
servers reported zero game ticks during force loading. Each generator
used three CPU workers on Windows x86-64. The Rust release run verified
100 requested and 156 supporting chunks in 10.0 s with center spawn
(6125600, 120, −7312368).

| Compared saves | Changed blocks | Changed chunks | Block entities | Shared positions | Different at shared positions |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rust vs frozen A | 34,763 | 92 | 388 / 323 | 171 | 4 |
| Rust vs frozen B | 33,717 | 92 | 388 / 345 | 173 | 4 |
| Frozen B vs frozen A | 24,807 | 75 | 345 / 323 | 200 | 4 |

Biome cells, structures, POI records and creature type counts by chunk
matched in all three comparisons. The four differences at shared positions
in Rust vs A were different block entity types. Rust had 265 sensors,
57 catalysts and 37 shriekers against 209, 54 and 31 in A. Sculk replacing
deepslate and sculk veins replacing air dominated both Rust and stock
differences. Differences in pending marks, lighting, updates, heights and
entity data remain. The [isolated patch](multiface.md#sculk-patches) and
[city templates](relic-blocks.md) have separate ordered tests. The cause
of the composed variation remains open.

Run each command from the repository root on a fresh path with the
[cache](version-data.md) prepared. Use the EULA flag only after accepting
the Minecraft EULA. Compare the stopped original worlds before opening
them for play.

```powershell
crabgen create test/runs/decorated-dev/cli-04-city 160 6125600 -7312368 --seed 12345 --spawn-at-center --threads 3 --data test/runs/data-dev/26.4
foreach ($trial in "city-one","city-two") {
    python test/vanilla/vanilla.py --out test/runs/$trial --seed 12345 --side 160 --center 6125600 -7312368 --processors 3 --modes frozen --accept-eula
    python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-04-city test/runs/$trial/01-frozen/world --offline-plan test/runs/$trial/plan.json
}
python test/vanilla/check_decorated.py test/runs/city-two/01-frozen/world test/runs/city-one/01-frozen/world --offline-plan test/runs/city-one/plan.json
```

## Woodland mansion and stronghold

These Windows x86-64 trials use seed 12345, center spawn and three
workers. The two unmodified 26.4 references each measured zero game
ticks during force loading. Compare before any activation of the Rust
world. All requested chunks passed native readback.

| Trial | Target chunks | Supporting chunks | Different blocks | Chunks with different blocks | Equal block entities by position |
| --- | ---: | ---: | ---: | ---: | ---: |
| Mansion | 196 | 204 | 107,348 | 175 | 150 / 150 |
| Stronghold | 256 | 228 | 36,044 | 176 | 191 / 191 |

For the [woodland mansion](mansion-blocks.md), chunks 494489 through
494502 by 298268 through 298281 contained 134 chests, eleven spawners,
five banners, 19 vindicators, three evokers and 14 allays in both saves.
Three chunks differed in animal type counts. The largest block differences
were dark oak leaves and logs.

The [stronghold](stronghold-blocks.md) at (803, 971) requires a layout
retry. The square covers chunks 795 through 810 by 963 through 978.
It also contains a plains village and trial chambers. Rust saved four
chickens where stock had four pigs in the area. Two chunks differed
in creature type counts. Oak leaves were the largest block difference.

Both trials matched structure metadata, biome cells and points of
interest. Block entity list order, raw entity data, lighting, ticks,
heights and marks still differ. An equal record at a shared block
position includes that record's full payload. It says nothing about
order within the chunk list.

With the [local cache](version-data.md) and stock controller prepared,
use new paths for each trial. Include the EULA flag only after accepting
the Minecraft EULA.

```powershell
crabgen create test/runs/decorated-dev/cli-05-mansion 224 7911936 4772400 --seed 12345 --spawn-at-center --threads 3 --data test/runs/data-dev/26.4
python test/vanilla/vanilla.py --out test/runs/mansion-one --seed 12345 --side 224 --center 7911936 4772400 --processors 3 --modes frozen --accept-eula
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-05-mansion test/runs/mansion-one/01-frozen/world --offline-plan test/runs/mansion-one/plan.json
crabgen create test/runs/decorated-dev/cli-06-stronghold 256 12848 15536 --seed 12345 --spawn-at-center --threads 3 --data test/runs/data-dev/26.4
python test/vanilla/vanilla.py --out test/runs/stronghold-one --seed 12345 --side 256 --center 12848 15536 --processors 3 --modes frozen --accept-eula
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-06-stronghold test/runs/stronghold-one/01-frozen/world --offline-plan test/runs/stronghold-one/plan.json
```

## First target-only results

Windows x86-64 release build, Ryzen 7 5800X, 512 × 512 blocks. Both axes
cover chunks 1008 through 1039 for seed 12345 and −16 through 15 for
seed 0. Timings include region compression, writes and Rust readback.
Concurrent development builds and trials make these individual
observations unsuitable as comparative throughput claims.

| Seed | Workers | Slots | Time | Terrain / entity / POI records |
| --- | ---: | ---: | ---: | ---: |
| 12345 | 1 | 90,006 | 59.27 s | 1,024 / 23 / 0 |
| 12345 | 4 | 90,006 | 21.05 s | 1,024 / 23 / 0 |
| 0 | 4 | 69,425 | 21.87 s | 1,024 / 16 / 7 |

The one and four worker runs matched on every compared field. All four
terrain region files also had identical SHA-256 digests. All 21 carts
and six guardians for seed 12345 matched frozen trial 03 by position
and every field except UUID. Frozen trial 02 contained one additional
cart. The seed-zero fixture had 19 carts. All 18 in the stopped save
matched by position and non-UUID fields.

The independent pre-start checks found **zero biome differences** in
201,326,592 positions. The first seed differed from frozen trial 02 in
162,233 blocks across 657 chunks. Seed zero differed from its first
frozen trial in 346,999 blocks across 820 chunks. Missing trial chambers
account for many changes to deepslate. The other unplaced families
linked to these grids were igloos, cold ruins, snowy villages, beached
shipwrecks and two types of abandoned camp. A second frozen seed-zero
vanilla run with two JVM processors differed from the first with six
processors in 245,427 blocks across 647 chunks, primarily foliage.
This measures reference variation. It does not excuse any Rust mismatch.

The first stock continuation test used the target-only seed 12345
fixture before adding the entity store. All 1,024 counters survived both
loads. Both had 7,350 changed blocks compared with the offline fixture,
including 5,194 water blocks changed to bubble columns. The independent
neighbor and activation checks must account for the remaining differences.
