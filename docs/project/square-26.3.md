# Compare a Java 26.3 owner square

[The square checker](../../test/vanilla/live263_square.py) compares a
rectangle of Rustolia owner snapshots with two to eight independent,
stopped vanilla 512 × 512 block trials. It reuses the [window checker](window-26.3.md)
for block states, quart biomes, ordered post-processing marks and both
ordered tick queues. It additionally tests whether **one reference trial
matches all five fields of a given chunk**.

Each selected chunk contributes 98,304 block states and 1,536 biome values.
A full 32 × 32 square covers 100,663,296 blocks and 1,572,864 biome values.
The default comparison excludes heightmaps, lighting, structures, block
entities, mob records, network packets and persistence. Use the
[structure-enabled check](structure-square-26.3.md) for additional
structure and block entity diagnostics on a different set of saves. A matching owner snapshot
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

## Tree callbacks

[Rustolia 986ee498](https://github.com/RustoliaMC/Rustolia/commit/986ee4982a5566a52d1fc9b5ccb89dc8c850b3bb)
visits [both sides of exposed tree faces](tree-edges-26.3.md) in the bound decorator. It
records delay-zero requests on the target chunk. In a second 164-second
capture, all 1,024 block summaries and quart results stayed unchanged.
The same 473 chunks still carried the same number of pending marks.

| Result | Before | With tree callbacks |
| --- | ---: | ---: |
| Owner block ticks | 3,461 | 66,399 |
| Owner fluid ticks | 3,211 | 3,226 |
| Ordered block lists equal to all four trials | 604 | 655 |
| Ordered fluid lists equal to all four trials | 628 | 634 |
| All five fields equal to every trial | 210 | 215 |
| All five fields equal to at least one trial | 275 | 288 |

| Trial | Block ticks missing / extra | Fluid ticks missing / extra | Whole chunks matched |
| --- | ---: | ---: | ---: |
| One processor, first | 8,099 / 6,175 | 12,535 / 3 | 258 |
| One processor, second | 8,137 / 6,759 | 12,532 / 3 | 263 |
| Two processors, first | 8,367 / 6,751 | 12,532 / 4 | 251 |
| Two processors, second | 7,927 / 6,441 | 12,532 / 3 | 266 |

The counts include both callback errors and differences in which trees
grew. Trace the same placement history before attributing a missing or
extra tick to an individual callback.

## A second seed across the origin

For a separate pair of stopped squares, use the same release and cache,
one reported processor and no structures. The EULA flag records prior
acceptance for these two trial directories.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 0 --center 0 0 --side 512 --processors 1 --modes frozen frozen --compare --out test/runs/live263/full-zero --accept-eula
```

Use the [host square test](https://github.com/RustoliaMC/Rustolia/blob/e0f15ce1/tests/crabgen_live/square.rs)
with `CRABGEN_SQUARE_SEED_ZERO_263=1` and `CRABGEN_SQUARE_SIDE_263=3`.
Point `$owner` at its new nine-file output directory.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_square.py --window $owner --seed 0 --square test/runs/live263/full-zero/01-frozen --square test/runs/live263/full-zero/02-frozen --bounds -2 -2 0 0
```

The two full Java controls differed at 217,239 block positions across
594 chunks. The smaller owner window at X and Z −2 through 0 touches
four Anvil regions. At the tree revision all 13,824 quart samples and
881,761 block states agreed with both controls. Another 372 blocks
matched one control. The host differed at 2,506 positions where both
controls agreed and 97 where they differed. Seven owners retained 662
marks. The nine held 1,511 block ticks and two fluid ticks in total.
No complete five-field record matched either trial.

## Wet supports in the preview

With the [26.3 biome filter and wet supports](https://github.com/RustoliaMC/Rustolia/commit/a849f58f660d416aca172c3cd5c1b5ea8880a270)
the same positive 81-chunk preview had 7,015 pending marks across 28
owners. All 124,416 quart biomes matched. The count of stable block
differences fell by 13 to 7,833. The 874 unseen block variants remained.
At least one trial matched all five fields for 23 owners. Relative to the
first frozen trial the host lacked 742 block ticks and 512 fluid ticks
and had 1,084 extra block ticks and two extra fluid ticks.

## Full squares after iceberg and support corrections

The [isolated host revision](https://github.com/RustoliaMC/Rustolia/commit/572c962d8a8b4caf8844b71330366f2aea91ba93)
used the same four independent forced passes, with the stock biome
resolver, additional support and wet callback rules and corrected iceberg
rotation. Both structure-free captures span 1,024 chunks. Use the
[original comparison](#first-complete-forced-capture) for seed 12345.
For seed zero use the [origin procedure](#a-second-seed-across-the-origin)
with side 32 and omit `--bounds` in the comparison.

| Field | Seed 12345, four trials | Seed 0, two trials |
| --- | ---: | ---: |
| Inclusive X and Z | 1008 to 1039 | −16 to 15 |
| Stable equal blocks | 100,582,903 | 100,256,430 |
| Stable block differences | 39,753 | 189,627 |
| Matched one observed block variant | 39,000 | 173,795 |
| Unseen block variant | 1,640 | 43,444 |
| Stable equal quart samples | 1,572,864 | 1,572,864 |
| Owners with pending marks | 196 | 191 |
| Pending owner marks | 36,630 | 33,646 |
| Owner block / fluid ticks | 67,364 / 6,017 | 213,858 / 1,024 |
| Ordered block / fluid lists matching every trial | 716 / 806 | 229 / 856 |
| All five fields equal to every trial | 338 | 37 |
| All five fields equal to at least one trial | 453 | 42 |

The earlier positive [tree capture](#tree-callbacks) matched at least
one trial on 288 complete records and left 84,802 marks. The new
capture lacked 7,139 block ticks and 9,745 fluid ticks relative to the
first trial and added 6,180 and four, respectively. These differences
combine placement, callback and activation effects. Multiple changes
landed between runs. The comparison cannot assign the improvement to
any single change.

Seed zero is a separate workload. Both stock saves retained 16 marks
absent from the host. Against the first control, the host lacked 91,590
block ticks and added 92,849. At 119,044 stable differences one side
was air and the other leaves. All of those cells were air at the
[carved terrain stage](terrain-26.3.md). Compare planting history and
leaf placement before tuning saved tick lists. See the [structure-enabled
capture](structure-square-26.3.md#first-complete-structured-square) for
a separate workload at seed 12345.

## Linked activation across fresh owners

Repeat the two structure-free captures with the [paired
transition](bubble-edge-26.3.md#player-delivery-and-restart) and
[falling neighbor rules](activation-bubble-26.3.md#falling-blocks-and-caps).
The four forced passes use separate temporary worlds. A callback can
reach a second eligible owner in the same fresh window. The union of
these captures does not reconstruct a continuous exploration history.

| Field | Seed 12345, four trials | Seed 0, two trials |
| --- | ---: | ---: |
| Stable equal blocks | 100,584,876 | 100,256,684 |
| Stable block differences | 37,780 | 189,373 |
| Matched an observed block variant | 39,047 | 173,797 |
| Unseen block variant | 1,593 | 43,442 |
| Stable equal quart samples | 1,572,864 | 1,572,864 |
| Owners with pending marks | 96 | 174 |
| Pending owner marks | 18,559 | 30,994 |
| Owner block / fluid ticks | 67,714 / 12,198 | 213,911 / 1,677 |
| Ordered block / fluid lists matching every trial | 763 / 901 | 232 / 877 |
| All five fields equal to every trial | 385 | 39 |
| All five fields equal to at least one trial | 515 | 44 |

Relative to the first trial at seed 12345 the host lacked 6,797 block
ticks and 3,564 fluid ticks and added 6,188 and four. At seed zero it
lacked 91,537 block ticks and 2,127 fluid ticks and added 92,849 and 15.
Both seed-zero controls retained 16 marks missing from the host.
The [tree investigation](https://github.com/RustoliaMC/CrabGen/issues/208)
checks placement history separately. These counts include all generation
stages before simulation and cannot attribute a difference to one stage.
