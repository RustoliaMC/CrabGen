# Java 26.3 feature order for one frozen ticket

A single forced chunk is enough to observe different feature orders. Two
independent seed-zero saves at chunk (3, −12) each visited 49 nearby feature
sources. Only one source occupied the same rank in both visits. The saves
differed at 509 block positions in the requested chunk after zero game ticks
elapsed during the request.

## Reproduce

Use the [Python test environment](testing.md#set-up-the-python-tools),
Java 25, the pinned 26.3 server bundle and a matching verified data cache
with reports. Keep recordings, extracted orders and saves under ignored
`test/runs/live263/forest-order`. Run commands from the repository root.

To record fresh trials, use an unused directory. Pass `--accept-eula` only
after accepting the [Minecraft EULA](https://www.minecraft.net/eula).
The controller launches the unmodified dedicated server twice, one trial
at a time. Both servers use the normal Overworld with structures off.
No Java agent or mod is required.

```powershell
$python = (Resolve-Path .venv/Scripts/python.exe).Path
$controller = (Resolve-Path test/vanilla/vanilla.py).Path
$settings = (Resolve-Path test/vanilla/ChunkGeneration.jfc).Path
$study = New-Item -ItemType Directory -Path test/runs/live263/forest-order
$previous = $env:JDK_JAVA_OPTIONS
Push-Location $study.FullName
try {
    $env:JDK_JAVA_OPTIONS = "-XX:StartFlightRecording=settings=`"$settings`",filename=events.jfr,dumponexit=true"
    & $python $controller --version 26.3 --no-structures --difficulty easy --seed 0 --center 56 -184 --side 16 --processors 1 --modes frozen frozen --compare --out one --java "$env:JAVA_HOME/bin/java.exe" --accept-eula
    if ($LASTEXITCODE -ne 0) { throw "Recording failed" }
} finally {
    $env:JDK_JAVA_OPTIONS = $previous
    Pop-Location
}
```

The launcher's Java version check can also create `events.jfr` in the
working directory. The [extractor](../../test/vanilla/live263_order.py)
uses only the recordings inside `one/01-frozen` and `one/02-frozen`.

```powershell
.\.venv\Scripts\python.exe -B test/vanilla/live263_order.py
.\.venv\Scripts\python.exe -B test/vanilla/live263_order.py --verify
.\.venv\Scripts\python.exe -B -m unittest discover -s test/vanilla -p test_live263_order.py -v
```

The first command runs [FeatureEvents.java](../../test/vanilla/FeatureEvents.java)
on each recording with one processor and a 180 MiB heap. It writes a new
`evidence` directory after both trials pass validation. Verification reads
the retained TSV files, recomputes the orders, checks the original JFR
hashes and rechecks both saves without starting Java. Use `--source` for
a different pair and `--out` for a separate evidence directory. The unit
tests use synthetic observations.

## What is recorded

The [JFR settings](../../test/vanilla/ChunkGeneration.jfc) enable
`minecraft.ChunkGeneration` at a zero duration threshold. Each
`evidence/<trial>/observed.tsv` contains all Overworld observations.
Fields in order are the namespaced status, chunk X, chunk Z, start in
epoch nanoseconds, elapsed nanoseconds and Java thread ID. Read timestamps
as integers. File order can differ from start order.

The recordings include spawn at block (−32, 69, 0), chunk (−2, 0).
The two fresh dependency sets overlap in early stages. The checker uses
their union and requires each coordinate once per stage. It checks the
completion times of prerequisite visits and checks the highest status
against the saved region records. The radii below are inclusive Chebyshev
distances in chunks for this [26.3 profile](reference-26.3.md).

| Stage | Radius around spawn | Radius around ticket | Events in each run |
| --- | ---: | ---: | ---: |
| Structure starts | 11 | 13 | 998 |
| Structure references | 3 | 5 | 170 |
| Biomes | 3 | 5 | 170 |
| Terrain | 2 | 4 | 106 |
| Features | 1 | 3 | 58 |
| Initialize light | 1 | 3 | 58 |
| Light | 0 | 2 | 26 |
| Spawn | 0 | 2 | 26 |
| Full | 0 | 2 | 26 |

Each trial contained 1,638 events and 998 chunks. The saved statuses
were 828 structure starts, 64 biomes, 48 terrain, 32 initialize light
and 26 full. Validation includes release, seed, preset, difficulty,
structure policy, ticket bounds, run clock, spawn, saved positions and
timestamps. The relative stage checks use JFR times. Region timestamps
and chunk save order do not establish a feature sequence.

## Replay contract

Read `evidence/01-frozen/order.txt` or `evidence/02-frozen/order.txt`.
Each has 49 lines, one signed decimal X and Z pair separated by one ASCII
space with LF line endings. Replay the lines in order on **one shared
9 × 9 terrain snapshot per trial**, retaining earlier writes and pending
work. Supply X −1 through 7 and Z −16 through −8, inclusive. This fits
the [seed-zero terrain baseline](terrain-26.3.md). Only sources X 0
through 6 and Z −15 through −9 get a feature turn. Each has its own
3 × 3 read and write window. The surrounding terrain ring can receive
writes.

The extractor rejects missing sources, duplicate stages, tied feature
start times and overlapping execution intervals for any two sources
whose windows intersect. An external feature center within five chunks
of the target could also touch the replay window and invalidates the
control. The closest spawn feature was eleven chunks away in both runs.
Compare each replay with its corresponding save and account separately
for later activation. These records observe the chunk-level feature
stage. They cannot timestamp individual tree attempts or recover the
missing history of earlier unrecorded squares.

## Observed pair

All selected events in each run used one worker thread. The span runs
from the earliest feature start to the latest feature completion and
includes gaps. Ranks are zero-based.

| Measurement | 01-frozen | 02-frozen |
| --- | ---: | ---: |
| Span in nanoseconds | 1,470,560,000 | 1,943,885,500 |
| Minimum gap between consecutive visits in nanoseconds | 4,500 | 8,800 |
| Rank of (3, −14) | 32 | 15 |
| Rank of (3, −15) | 40 | 32 |
| Rank of (2, −11) | 3 | 2 |
| Rank of (2, −12) | 22 | 1 |

Of the 1,176 pairs of centers, 287 reversed relative order, including 87
whose potential write windows intersect. Intersecting windows alone do
not show a change to the same state. The comparison in
`evidence/summary.json` measures the final saves for nested squares.

| Cumulative area | Changed blocks | Different block tick queues | Keys only in 01 | Keys only in 02 | Queues with reordered common keys |
| --- | ---: | ---: | ---: | ---: | ---: |
| Requested chunk | 509 | 1 | 98 | 161 | 1 |
| 5 × 5 full | 11,996 | 24 | 3,498 | 3,369 | 20 |
| 7 × 7 sources | 20,186 | 41 | 5,622 | 6,108 | 33 |
| 9 × 9 write window | 20,547 | 51 | 5,719 | 6,173 | 34 |

A tick key is the registry ID and absolute position within one queue.
All shared block tick keys retained their delay and priority. The
quart biomes, ordered postprocessing lists and fluid queues agreed
throughout the 9 × 9. This pair measures variation. Attributing each
change to a particular visit requires a separate replay.

## Check the forest witnesses

With a prior [isolated forest control](forest-26.3.md) and its terrain
baseline, optionally compare the tick keys in the northern receiver
(3, −15). Set `--forest` to the directory containing the three
transcripts. This adds `northern_tick_runs` to the console result
without changing the evidence.

```powershell
.\.venv\Scripts\python.exe -B test/vanilla/live263_order.py --verify --forest test/runs/live263/forest/v1
```

Both recordings put (3, −14) before (3, −15). Both saves had four oak
logs starting at (57, 78, −223), air at (62, 79, −215) and litter
state 33698 at (55, 78, −225). The isolated south-first transcript
`reversed` matched the first 192 consecutive block tick keys of the
336 stored at (3, −15). The first eight came from the southern source
in that transcript, followed by 184 from the northern source. All
192 requested delays were one and all saved delays and priorities were
zero. The other two transcripts produced no contiguous match joining
both sources. This comparison concerns the same ordered keys, without
assuming that every scheduled tick has unique provenance.

The pair (2, −11) and (2, −12) reversed order. Both saves retained five
birch logs at X 34, Z −176 from Y 89 through 93 and leaf state 326
at (34, 92, −177). A change in visit order need not change a particular
tree.

## Replay the recorded orders through Rustolia

The [isolated Rustolia control](https://github.com/RustoliaMC/Rustolia/blob/be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477/src/generation/crabgen/shadow/history.rs)
uses CrabGen [cab770c](https://github.com/RustoliaMC/CrabGen/commit/cab770c45538435ad8005f3182e1f5966b0cc81d).
The first measurement used Rustolia `1646aad23e0237cb2d529ee7faa1cee51015765e`
with the two test files committed as `be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477`.
The same binary included local stream queue instrumentation and a separate
mounted schedule test. Neither runs in the history cases. The latter test
failed in the wider suite when a block-only pass changed a mounted snapshot
before a dispatcher was available. That failure is tracked
[separately](https://github.com/RustoliaMC/CrabGen/issues/222).

1. Use the [host instructions](https://github.com/RustoliaMC/Rustolia/blob/be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477/CRABGEN.md#adjacent-tree-histories)
   with `CRABGEN_TERRAIN_263` pointing at the verified seed-zero baseline.
   Set `CRABGEN_ORDER_263` to the absolute path of the verified
   `forest-order/evidence` directory. Set `CRABGEN_ORDER_CAPTURE_263` to
   a new output path. From the host checkout run the following test.

   ```sh
   cargo test --locked --release -p rustolia --lib observed_feature_orders_seed_zero_forest -- --ignored --nocapture --test-threads=1
   ```

2. From the CrabGen root, with the same capture variable available, run
   the [comparison](../../test/vanilla/live263_order_host.py). By default
   it reads `blocks.tsv` from `test/runs/live263/repeat`. Supply
   `--blocks` for a different control path. It revalidates the recordings
   and saves, the sequence of sources and the host biome mapping.

   ```powershell
   .\.venv\Scripts\python.exe -B test/vanilla/live263_order_host.py --host $env:CRABGEN_ORDER_CAPTURE_263
   ```

Each ordered plan matched a separate serial replay of the same visits
on a shared mutable grid. The checker compares host output **before
activation** to each stopped Java save. The full area is the inner 5 × 5
containing 2,457,600 blocks. The center is included in that total. Across
all six comparisons all 38,400 quart biomes agreed per area.

| Host traversal | Java save | Center block differences | 5 × 5 block differences | 5 × 5 identical block queues |
| --- | --- | ---: | ---: | ---: |
| First recording | First | 7 | 2,943 | 10 |
| First recording | Second | 516 | 12,945 | 0 |
| Second recording | First | 514 | 11,922 | 1 |
| Second recording | Second | 11 | 5,167 | 9 |
| X advancing fastest | First | 909 | 18,594 | 0 |
| X advancing fastest | Second | 927 | 17,356 | 0 |

Using the corresponding order reproduced all 219 and 282 distinct center
block tick keys and their saved delays and priorities. The common prefixes
ended after 54 and 47 entries. Preserve first requests and compare queue
order separately. A matching set cannot establish equivalent callbacks.
Both center comparisons missed short grass starting at (59, 82, −190).
Differences elsewhere include whole tree crowns.

The 3 × 3 FULL prerequisite for each potentially ticking holder places
the earliest local activation after the last feature completion by at
least 146.5844 ms and 130.5741 ms respectively. The bound uses the latest
FULL completion in each neighborhood, then the earliest of those nine
times. It excludes overlap in this pair under that admission rule. JFR
does not timestamp individual postprocessing callbacks. Later activation
can still change the saved result.

These comparisons isolate a large order effect on one seed. They give no
universal traversal and no live scheduling guarantee. Continue tracking
[shared feature history](https://github.com/RustoliaMC/CrabGen/issues/215)
and [placement](https://github.com/RustoliaMC/CrabGen/issues/219).

## Lower rock control

The two captures also differed below Y 64. A
[two-source control](https://github.com/RustoliaMC/Rustolia/blob/1924a04202db6701c33ef645b3ad50746af70e16/src/generation/crabgen/shadow/history.rs)
isolates a cause independently of trees. It uses the same 12 pristine
carved columns for each run, X 2 through 4 and Z −13 through −10.
Run step 6 slots 3, 5 and 7 for the lower granite, diorite and andesite
placements. Visit (3, −12) and (3, −11) in each order, then each alone.
Compare all 32,768 center cells from Y −64 through 63.

All 61 changing cells agreed with both recorded states, with no extra
changes in the isolated comparison. All began as stone. The first save
had 50 diorite and 11 andesite at these positions. The second had
61 granite. In each case the later source produced the observed state
when run alone. The control establishes the effect of reversing these
two sources. It cannot attribute the rest of the forest to this pair.

To reproduce, use the [terrain baseline](terrain-26.3.md) in
`test/runs/live263/terrain` or pass its directory with `--terrain`.
After verifying the two order captures, run this from CrabGen.

```powershell
.\.venv\Scripts\python.exe -B test/vanilla/live263_order.py --verify --rocks test/runs/live263/forest-order/rocks.tsv
$env:CRABGEN_ROCK_263 = (Resolve-Path test/runs/live263/forest-order/rocks.tsv).Path
```

The optional output must be directly under the forest study directory.
It verifies an existing file byte for byte or creates a new one.
The control requires opposite relative orders and refuses a pair with
other kinds of underground differences. A new pair may have different
orders or additional changes. Keep those as separate observations.
The table uses ascending Y, Z, X. Its six tab-separated columns contain
absolute X, Y, Z, terrain ID, south-first ID and north-first ID.
The measured table's SHA-256 was
`2141a9415aa485208653d57da6c48651176e51646115d3d71f90fa1b759b874f`.

Run the [host test](https://github.com/RustoliaMC/Rustolia/blob/1924a04202db6701c33ef645b3ad50746af70e16/CRABGEN.md#isolated-lower-rock-placement)
with the same terrain inputs. The first run used CrabGen
`9c319b1d02d116aed787e9d1947768b86523c454`, Rustolia
`be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477` and local changes subsequently
committed through `1924a04202db6701c33ef645b3ad50746af70e16`. These
included the cache adapter, queue instrumentation, mounted tick guard,
activation publication and rock tests. Only the last test uses this
table.

## Generation heights after neighboring feature writes

The 26.3 placement modifiers distinguish `WORLD_SURFACE_WG` and
`OCEAN_FLOOR_WG` from the live heightmaps. A fresh feature stage can
see changed blocks at a column while a generation height lookup at
that column still returns its earlier terrain value.

Recheck the recorded saves against the independent end-of-terrain
control. Use the same two verified recordings and 9 × 9 terrain window
as for the feature replay. The [checker](../../test/vanilla/live263_wg.py)
verifies the control's version, hashes, seed and settings, decodes the
packed nine-bit values, and checks status and map presence for every
owner. A change to a retained generation height fails the comparison.

```powershell
.\.venv\Scripts\python.exe -B test/vanilla/live263_wg.py
.\.venv\Scripts\python.exe -B -m unittest discover -s test/vanilla -p test_live263_wg.py
```

At the end of terrain, the generation and live maps matched at all
20,736 X/Z positions per map. In each stopped save the 25 full chunks
lacked both generation maps. The other 56 contained both. Every retained
generation value matched its terrain control, including the outer ring
that received writes before its own feature visit.

| Recording | Status | Positions per map | Live surface differs from saved WG | Live ocean floor differs from saved WG |
| --- | --- | ---: | ---: | ---: |
| First | Initialize light | 6,144 | 3,901 | 2,973 |
| First | Terrain | 8,192 | 365 | 179 |
| Second | Initialize light | 6,144 | 4,075 | 3,183 |
| Second | Terrain | 8,192 | 341 | 165 |

Use the [terrain result](integration-contract.md#operations) to retain
both original maps for a fresh decoration window. Update the live maps
as writes arrive. These comparisons cannot recover a missing map on a
full, previously saved or player-edited owner.

### Recheck both recordings with generation heights

The [Rustolia adapter](https://github.com/RustoliaMC/Rustolia/blob/bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b/src/generation/crabgen.rs)
retains the original surface next to the ocean floor in each fresh
input. The extra 256 heights cost 512 bytes. The host reads this map
only for an explicit `WORLD_SURFACE_WG` placement. A test places grass
with and without earlier writes at the two origins (58, −193) and
(49, −185). Even with live surfaces at 88, the sampled Y values
remained 83 and 87. The test recovered all six target grass positions.

The host replay used CrabGen `9c319b1d02d116aed787e9d1947768b86523c454` and
Rustolia `1924a04202db6701c33ef645b3ad50746af70e16` with the generation
heights and tests committed as `bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b`.
The same binary included mounted scheduled update changes committed
as `c35803b9d17b1c59086d86c0cabf700fe7c39282`. The replay never starts a
simulation dispatcher. The first result table above retains the
previous host baseline.

| Traversal and save | Block differences in 25 chunks | Quart differences | Identical ordered block queues |
| --- | ---: | ---: | ---: |
| First recording and first save | 0 | 0 | 25 |
| Second recording and second save | 0 | 0 | 25 |
| Either recording and opposite save | 11,996 | 0 | 1 |
| X advancing fastest and first save | 17,413 | 0 | 0 |
| X advancing fastest and second save | 17,927 | 0 | 0 |

The two corresponding results matched all 2,457,600 blocks and 38,400
quarts per run. The 7,838 and 7,709 retained block requests matched in
key, order, delay and priority, including the center oak leaf at
(55, 85, −190). No special block tick ordering was added.

Use the [replay instructions](#replay-the-recorded-orders-through-rustolia)
with the updated host and add `--require-matched` to the Python comparison.
The check fails if either corresponding 25-chunk area has a missing or
different block, quart or retained block queue. It passed on the new
captures and rejected the original host captures. The opposite-order
and X-fast comparisons remain diagnostic. This check does not cover
fluid queues, activation marks, simulation or autonomous selection of
a live feature order.
