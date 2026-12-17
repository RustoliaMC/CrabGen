# Compare a Java 26.3 owner square

[The square checker](../../test/vanilla/live263_square.py) compares a
rectangle of Rustolia owner snapshots with two to eight independent,
stopped vanilla 512 × 512 block trials. It reuses the [window checker](window-26.3.md)
for block states, quart biomes, ordered post-processing marks and both
ordered tick queues. It additionally tests whether **one reference trial
matches all five fields of a given chunk**.

Each selected chunk contributes 98,304 block states and 1,536 biome values.
A full 32 × 32 square covers 100,663,296 blocks and 1,572,864 biome values.
The comparison excludes heightmaps, lighting, structures, block entities,
mob records, network packets and persistence. A matching owner snapshot
only establishes agreement on the five tested fields at capture time.

## Run

Use the [test Python environment](testing.md#set-up-the-python-tools)
and [prepared 26.3 reports](version-data.md). The four default frozen
references are the two trials each from `full-one` and `full-pilot` in
[the window comparison](window-26.3.md#inputs-and-command). They use
seed 12345, easy difficulty, structures off and the normal Overworld.
The default area is inclusive chunk X and Z 1008 through 1039.

Set `$owner` to a flat directory of uncompressed `X.Z.nbt` files with
absolute chunk coordinates. Each file must hold a full 26.3 owner
snapshot with `rustolia:terrain` equal to `biome_features`. Capture cold
snapshots before edits. Keep the owner's seed, settings, request order,
freeze state and build identity with the run record. This information
cannot be recovered reliably from the individual files.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_square.py --window $owner --details test/runs/live263/square-rows.jsonl > test/runs/live263/square-summary.json
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_square.py -v
```

Use fresh output paths. The optional `--details` must name a new JSONL
file under `test/runs/live263`. The driver holds its contents in a
temporary file there until the comparison succeeds. Allow room for two
copies during publication. Without `--details` only the JSON summary
goes to standard output. The checker never starts Java or Rustolia.

For any subset pass `--bounds MIN_X MIN_Z MAX_X MAX_Z` in inclusive
absolute chunk coordinates. Only those owner files are read. The
following examples reproduce the two cold 3 × 3 checks when each
variable points to its respective `cold/window` directory.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_square.py --window $mounted --bounds 1023 1023 1025 1025
.\.venv\Scripts\python.exe test/vanilla/live263_square.py --window $bubble --bounds 1025 1022 1027 1024
```

To use other references, supply `--square PATH` once per distinct frozen
trial directory and `--seed N` for the expected signed world seed. Use
`--data PATH` for a different pinned cache. All trials must cover the
same chunk-aligned 32 × 32 square and all four requested 16 × 16 batches
must complete at the same frozen game time. The driver verifies the
controller plans, batch coverage, saved settings and coordinates. A missing
selected file, wrong stage, incompatible trial or invalid record aborts
the comparison. A valid comparison can report differences.

## Reading the report

The summary names the trials in comparison order. `stock_pairs` lists
the trial index pairs used for stock-to-stock counts. `totals` follows
the window checker's definitions, including all four cell categories
and multiplicity-preserving tick and mark comparisons.
`owner_chunks_with_posts` counts owners that still have pending work.
A full status alone does not establish successful activation.

The `chunks_by_category` counts classify a whole chunk across the five
fields. The same meanings apply to each detail row's `category`.

| Category | All stock trials agree | One stock trial matches every field |
| --- | --- | --- |
| `stable_equal` | Yes | Yes |
| `stable_difference` | Yes | No |
| `observed_variant` | No | Yes |
| `unseen_variant` | No | No |

An owner combining blocks seen separately in two stock saves can be an
unseen variant even when every individual cell was observed somewhere.
A queue permutation is a difference even when counts and entries match.
`matching_chunks_per_trial` gives per-save exact counts. Only a single
trial matching every selected chunk establishes agreement with that
particular reference rectangle.

The JSONL file has one record per selected chunk, ordered by increasing
Z then X. It includes the matching trial indices, owner stage and
`LastUpdate`, per-trial differences, up to eight cell examples and eight
frequent transitions per array, plus the first differing event in each
distinct queue comparison. Look up numeric IDs in that field's `names`
map. Blocks use the pinned registry including properties. Biomes use
sorted names from the prepared registry. A biome position is the minimum
block corner of the corresponding quart. A tick contains type, X, Y, Z,
relative delay and priority. Marks preserve section, packed offset and
absolute coordinates.

## Planning a larger capture

Use a mounted, structures-off test world and freeze the region clock
before requesting terrain. Collect immutable images on the owning
scheduler and serialize on the test thread. A single-column async load
can leave post-processing pending. For the current forced-view path
the 5 × 5 preparation supplies a complete neighborhood for only the
inner 3 × 3, and earlier retained publications can prevent activation.
Record a forced capture separately from a real player delivery test.

One way to sample the default area is to use centers
`(1009 + 3i, 1009 + 3j)` for `i,j` from 0 through 10. Split by the
two parities `(i % 2, j % 2)` into four fresh worlds. Centers within
one world then have disjoint 5 × 5 footprints. Take only the inner
3 × 3 from each center and omit the extra X or Z 1040. This samples
1,024 owners in separate neighborhoods. It cannot measure the history
of one continuous player traversal.

For negative coordinates, the [terrain probe](terrain-26.3.md) includes
`negative` at seed 0, chunk (−1, −1), and `zero` at seed 0, X and Z
−16 through 15. Those are earlier-stage fixtures. Generate a separate
pair of [frozen square saves](live-save-26.3.md#run-a-pair-of-frozen-trials)
with `--seed 0 --center 0 0 --side 512` and matching owner inputs for
a full-status comparison. Check possible spawn activity before treating
these as cold captures. Start with `--seed 0 --bounds -2 -2 0 0` plus
the two `--square` paths. This crosses both region boundaries at zero.

## Measured controls

A stock-only control fed the first frozen square's five decoded fields
back into the comparison as the candidate. Among the four saves, 689
chunks agreed exactly across these fields and 335 varied. There were
40,640 block positions with multiple observed values, zero differing
quart biomes and no pending marks. Ordered block ticks varied in 108
chunks and fluid ticks in 23. The first trial matched itself across
all 1,024 chunks, as expected. These numbers measure stock variation.

A local run of that control used one CPU, about 157 MiB sampled peak
resident memory and 22 seconds. The per-chunk JSONL would occupy about
1.4 MiB. Runtime and detail size depend on mismatches. The checker
binds the registry once, reads one chunk at a time and reuses at most
16 reference regions of at most 12 MiB apiece. Owner files are limited
to 4 MiB each. Use only trusted local test files. Earlier owner window
files were roughly 21–30 kB each, suggesting about 24 MiB for a typical
square before filesystem padding. Temporary mounted saves, build outputs
and reference trial directories require additional space.

The two `eng6` owner windows reproduced the window checker's exact
totals. Both contained the same [single mushroom difference](mushroom-26.3.md).
Both `eng7` windows matched all four frozen references on all five fields.
The two windows overlap in two chunks, giving 16 distinct observed owners.
These smaller checks do not establish full-square owner agreement.

## Initial forced sample

A nine-by-nine preview at inclusive X and Z 1008 through 1016 exercised
multiple disjoint requests in the same frozen world. Four passes captured
81 separate owners in 33 seconds on the local Windows test build.
All 124,416 quart samples matched. Of 7,962,624 blocks, 7,941,936 matched
all four references and 11,968 matched a known variant. There were 7,846
stable differences and 874 unseen variants. Nine whole chunks matched
every reference and one matched at least one differing trial.

The owners retained 11,292 marks across 49 chunks. They held 31 block
ticks and 89 fluid ticks. The first frozen reference had 10,870 block
ticks and 668 fluid ticks. Of the missing block ticks, 10,526 were leaf
ticks with delay zero. Those coordinates were absent from the retained
marks. Correcting postprocessing alone cannot establish tick parity.

## First complete forced capture

On Windows x86-64, the initial host square (`eng8`, same generator as
[Rustolia 0ab6f2bd](https://github.com/RustoliaMC/Rustolia/commit/0ab6f2bd20d21c76d70f56c64a6df9c20dc96043))
took 164 seconds for four cold passes. This was an unoptimized host library
with a separate optimized test executable. The 121 overlapping requests
across independent saves include 3,025 decorated chunks. Use this timing
for planning tests only. It includes startup and shutdown and uses different
request histories from the vanilla controller.

All 1,572,864 quart samples matched every stock trial. The other results
below use the default trial order. An ordered event list counts once per
chunk, regardless of the number of entries.

| Field | Equal to all | Different from a stable result | Matches a variant | Differs from all variants |
| --- | ---: | ---: | ---: | ---: |
| Block states | 100,580,166 | 42,490 | 38,984 | 1,656 |
| Block tick lists | 604 | 312 | 11 | 97 |
| Fluid tick lists | 628 | 373 | 2 | 21 |
| Post-processing lists | 551 | 473 | 0 | 0 |
| Whole five-field chunks | 210 | 479 | 65 | 270 |

For 275 of 1,024 chunks, at least one stock trial matched all five fields
together. The four trials matched 246, 253, 242 and 254 chunks respectively.
Different trials can match the same chunk. The host retained 84,802 marks.
It stored 3,461 block ticks and 3,211 fluid ticks.

| Trial | Different block states | Block ticks missing / extra | Fluid ticks missing / extra |
| --- | ---: | ---: | ---: |
| One processor, first | 58,859 | 64,906 / 44 | 12,548 / 1 |
| One processor, second | 59,660 | 64,357 / 41 | 12,545 / 1 |
| Two processors, first | 62,884 | 64,608 / 54 | 12,544 / 1 |
| Two processors, second | 58,849 | 64,450 / 26 | 12,545 / 1 |

Across the six pairs of vanilla runs the block differences ranged from
18,117 to 27,881. The host exceeded that range in all four comparisons.
A stable difference means only that the four selected references
agreed. Neighbor placement order can still produce different valid
inputs to a feature. Track [tree edge callbacks](https://github.com/RustoliaMC/CrabGen/issues/201)
separately from [activation](https://github.com/RustoliaMC/CrabGen/issues/194)
and compare the same five fields after each change.
