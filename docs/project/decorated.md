# Decorated Overworld save trials

[Trial](../../src/decorated.rs) assembles terrain, structure density,
decoration, lighting, heightmaps, pending work, block entities, points
of interest and selected structure mobs from a verified 26.4 cache.
It takes no vanilla save as input. The [example](../../examples/decorated_world.rs)
writes fresh private fixtures only. A `minecraft:full` status in these
trials deliberately exercises the full record reader. It does not certify
a finished generator.

## Work and ordering

The target is limited to 32 chunks per axis. For a 32 × 32 target,
prepare a 38 × 38 grid. Each lighting task reads the final blocks in its
3 × 3 window. A second ring provides the decoration centers that can
write into that window and a third supplies those centers with terrain.
With structures enabled, prepare another eight chunks of possible owners
on each side. Apply fresh density adjustments to all 1,444 carved chunks.
Run 1,296 decoration centers in north to south rows with X increasing,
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
Creature groups and missing structures are still absent. By default the example also writes the three [supporting rings](#preserving-neighbor-work).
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

The inner two rings include every center that completed decoration outside
the requested square. These 272 records have `minecraft:initialize_light`
status. The outer 148 have `minecraft:terrain` status. They retain
neighbor writes, the pre-zoom biome palettes and existing generation
heightmaps. Both stages save all six heightmaps, ordered marks, queued
ticks, starts and references. Protochunks embed their resident entities,
omit the full-chunk packing flag and have no completed light tag. POI data
remains in its own store. The checker verifies all three rings before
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
