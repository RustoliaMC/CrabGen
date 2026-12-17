# Compare a live 26.3 owner window with frozen saves

[The window checker](../../test/vanilla/live263_window.py) compares nine
in-memory Rustolia owner snapshots to independent stopped vanilla trials.
Use a cold capture before the marker edit. This measures the owner at a
particular point in the loading sequence. It does not inspect the client
packet, lighting, persistence or a rejoin. Use the
[center pilot check](../../test/vanilla/check_live263.py) for those
separate observations.

## Inputs and command

Use the [Python test environment](testing.md#set-up-the-python-tools),
a verified [26.3 cache](version-data.md) with reports and the
[512-block frozen square trials](activation-bubble-26.3.md#reproduce-the-reference).
The default references are `01-frozen` and `02-frozen` under each of
`test/runs/live263/full-one` and `test/runs/live263/full-pilot`.
Both pairs use seed 12345, easy difficulty, normal Overworld, structures
disabled and an unchanged game clock. The former used one reported
processor, the latter two. Each selected chunk must be in the actual
request batches. The Python comparison never starts Java.

Supply the directory containing nine uncompressed NBT files named
`X.Z.nbt` using absolute chunk coordinates. For the default center this
covers X and Z from 1023 through 1025 inclusive. Each owner record must
identify the expected full 26.3 chunk with all 24 Overworld sections.
The records do not identify the generation seed, server difficulty or
activation history. Obtain those from the capture setup.

From the CrabGen root, with `$window` set to that directory, run

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_window.py --window $window --details test/runs/live263/window.jsonl
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_window.py -v
```

Pass `--center 1026 1023` for a different center with a matching capture.
Use repeated `--square PATH` options for two to eight distinct trial
directories, each containing `run.json` and `world/`. `--data PATH`
selects a different local 26.3 cache. Owner files are limited to 4 MiB
and reference regions to 12 MiB apiece for this local test. Use only
trusted test files. The checker visits one coordinate at a time.
Keep capture contents and generated reports local.

## Reading the result

The JSON summary goes to standard output. A completed comparison may
contain differences. Trial indices follow the `trials` list, while
`stock_pairs` gives the index pairs for stock-to-stock counts. Each
chunk contributes 98,304 block states and 1,536 quart biomes. The checker
uses the pinned registry including block properties, independent of
palette or compound order. It reports the first eight different cells
and up to 20 common transitions per array and chunk.

| Classification | Vanilla observations | Owner observation |
| --- | --- | --- |
| `stable_equal` | All the same | Matches |
| `stable_difference` | All the same | Differs |
| `observed_variant` | At least two values | Matches at least one |
| `unseen_variant` | At least two values | Matches none |

The same classification applies to each entire ordered event list per
chunk. A permutation can have zero missing and extra entries and still
differ. Missing and extra counts preserve multiplicity. Delays are compared
as stored, relative to each save's clock. The owner and reference
`LastUpdate` values need not agree. The terms stable and variant are
limited to the selected reference trials.

Optional `--details` writes a new JSONL file under `test/runs/live263`.
Each differing cell includes the absolute block position, owner value and
all stock values. A quart uses its minimum block corner. Event rows group
identical reference lists and show the complete ordered lists alongside
missing and extra entries. Ticks use `[type,x,y,z,delay,priority]`.
Post-processing entries use `[section_y,packed_offset,x,y,z]`. Duplicate
marks remain in their original order. Equal rows are omitted.

## First measured capture

The first 3 × 3 observation (`eng3d`) was centered on (1024, 1024).
The four stock trials agreed on all 884,736 block states, 13,824 quart
biomes and all three ordered event lists in each chunk. Owner
`LastUpdate` was zero and frozen trial game time was one. The table
shows owner values before any player edit.

| Chunk | Different blocks | Owner marks | Owner / stock block ticks | Owner / stock fluid ticks |
| --- | ---: | ---: | ---: | ---: |
| 1023, 1023 | 0 | 124 | 0 / 16 | 0 / 1 |
| 1024, 1023 | 0 | 0 | 0 / 0 | 0 / 0 |
| 1025, 1023 | 4 | 0 | 0 / 0 | 0 / 18 |
| 1023, 1024 | 2 | 35 | 0 / 0 | 0 / 3 |
| 1024, 1024 | 0 | 0 | 8 / 8 | 2 / 2 |
| 1025, 1024 | 3 | 0 | 5 / 5 | 1 / 1 |
| 1023, 1025 | 16 | 0 | 5 / 7 | 0 / 58 |
| 1024, 1025 | 281 | 0 | 4 / 5 | 0 / 0 |
| 1025, 1025 | 8 | 135 | 0 / 5 | 0 / 24 |
| Total | 314 | 294 | 22 / 46 | 3 / 107 |

All quart biomes matched. The owner had 32 water sources where stock had
dragging bubble columns and one brown mushroom at (16404, 65, 16393)
where stock had air. The other 281 differences at (1024, 1025) comprised
182 owner gravel states, 98 transitions involving copper ore variants
and one dirt versus clay difference. The comparison alone cannot
attribute those differences to an algorithm or loading order.

The owner queues were ordered subsequences of the stock queues. Missing
entries comprised 12 gravel, eight sand and four bubble-column block
ticks, plus 104 water ticks. Sand and gravel had delay 2. Bubble columns
and water had delay 5. All missing entries had priority 0. The stock
saves had no remaining marks. Compare the [activation probe](activation-26.3.md)
for why full chunks can still carry pending updates.

## Preserving generation heights and magma marks

In [Rustolia 80ac182e](https://github.com/RustoliaMC/Rustolia/commit/80ac182ec0aa5dc2355504e4ec9ada2b6548021e)
the generation ocean floor travels with each immutable input. Replaying
ore placement against a live column after an iceberg raised the surface
used to pass two height checks and consume random draws that the stock
path skipped. For gravel at (16387, 62, 16404) the check needed a height
of at least 57. The pre-decoration maximum was 51 and the later one 69.
For copper at (16387, 68, 16403) the minimum was 64, against 47 and 69.
Using the earlier floor for these features and the disk pass removed all
281 block differences in (1024, 1025).

Each magma placement now marks the block above. The [confined bubble
transition](activation-bubble-26.3.md) can install interior columns
on a private snapshot. The second frozen player at (1026, 1023) now
receives five downward bubbles, with the 19 water ticks preserved in
order through owner edit and restart. To save this capture choose
a fresh path in `CRABGEN_BUBBLE_CAPTURE_263`, then pass its
`cold/window` directory to the checker with `--center 1026 1023`.

| Center | Differing blocks out of 884,736 | Pending marks | Block ticks, host / stock | Fluid ticks, host / stock |
| --- | ---: | ---: | ---: | ---: |
| 1024, 1024 | 29 | 465 | 13 / 46 | 21 / 107 |
| 1026, 1023 | 3 | 348 | 0 / 5 | 39 / 39 |

The windows overlap. Each matched all 13,824 quart biomes against all
four frozen squares. Each of the 29 differences in the first window
was water awaiting a bubble update, apart from the single mushroom.
The higher count of pending marks includes newly recorded magma events
and whole deferred columns. A queue count alone cannot prove ordering.

## Repeated visits and water supports

[Rustolia bfe51b43](https://github.com/RustoliaMC/Rustolia/commit/bfe51b432ba3675dcef0a571268a222d0f65d29c)
added the [sand and repeated bubble checks](activation-bubble-26.3.md#nine-comparisons-with-the-activated-pilot).
The first window then matched all three ordered event lists. The second
still carried 262 marks at (1027, 1022) and 60 at (1027, 1023). In
[Rustolia 026c16f2](https://github.com/RustoliaMC/Rustolia/commit/026c16f227f103181edfe2495051293133b61649),
the [two additional supports](activation-bubble-26.3.md#tuff-and-deepslate-iron-ore-controls)
allowed all 322 visits without a new tick or a state change.

| Center | Matching blocks | Matching quart biomes | Pending marks | Ordered block / fluid ticks |
| --- | ---: | ---: | ---: | ---: |
| 1024, 1024 | 884,735 / 884,736 | 13,824 / 13,824 | 0 | 46 / 107 |
| 1026, 1023 | 884,735 / 884,736 | 13,824 / 13,824 | 0 | 5 / 39 |

The only difference against all four squares was the same
[brown mushroom](mushroom-26.3.md) in their overlap.

## Lit owner snapshots

[Rustolia 0ab6f2bd](https://github.com/RustoliaMC/Rustolia/commit/0ab6f2bd20d21c76d70f56c64a6df9c20dc96043)
marks successful patch mushroom writes. The [survival check](mushroom-26.3.md#rust-survival-check)
uses the maximum of block and sky light before publication. The extra
brown mushroom in the overlap disappeared. These two nine-chunk owner
windows cover 16 distinct chunks. Results against all four squares were
identical in each trial.

| Center | Matching blocks | Matching quart biomes | Pending marks | Ordered block / fluid ticks |
| --- | ---: | ---: | ---: | ---: |
| 1024, 1024 | 884,736 / 884,736 | 13,824 / 13,824 | 0 | 46 / 107 |
| 1026, 1023 | 884,736 / 884,736 | 13,824 / 13,824 | 0 | 5 / 39 |

The six live tests also passed. The [pilot](rustolia-26.3.md#frozen-player-activation)
matched the six stopped references on the separate packet, owner and
persistence checks. The cold windows do not measure a reused holder.
For example, on this revision moving west from (1026, 1024) brought
(1024, 1024) into the inner area with its original 30 marks still pending.
After moving back and west again and persisting a marker edit, it still
had zero gravel ticks and just the initial water tick.

The initial placement history can also differ. The pending west stock
trial already had air at the mushroom position before activation. The
host provisionally places the mushroom, then removes it at activation.
A later feature could observe that temporary block. Full scheduling
parity requires identifying when the stock worker saw published light.

## Movement into a retained column

The [movement test](https://github.com/RustoliaMC/Rustolia/blob/4dbf1692/tests/crabgen_live/retained.rs)
starts a frozen player at (1026, 1024). The first packet for (1024, 1024)
contains the expected gravel. The owner still has 30 marks, zero block
ticks and one fluid tick while the chunk is on the outer ring. A one-block
step west brings it inside the 3 × 3 area. The test checks both that owner
and the existing bubble column after moving west, east and west again.

[Rustolia c6516dfa](https://github.com/RustoliaMC/Rustolia/commit/c6516dfab52065ae6053d1dda6bf53d04dbee669)
plans queue-only transitions from the actual visible images. Its first
successful runs were followed by an intermittent failure. The planner
had all nine inputs and a valid replacement. The owner then rejected
the three inputs at X = 1023, Z = 1023 through 1025. An overlapping
stream can publish light on those holders between the two checks.

[Rustolia 4dbf1692](https://github.com/RustoliaMC/Rustolia/commit/4dbf1692f1d8a244821fa6f1570b5b70f2a4ec25)
replans once from current images when an input changed on the same
holder. The owner validates the entire read set again. Active writers,
replaced holders, dirty targets and unpacked queues still prevent an
installation. A successful target no longer has its original fresh image
and therefore cannot acquire the same ticks twice.

All 16 consecutive loopback runs and the separate seven-test integration
run passed at the [structure-enabled revision](rustolia-26.3.md#trial-chamber-request)
with structures disabled for this scenario. The retained owner had zero
marks, eight gravel ticks and two water ticks after each move and after
saving a marker edit. The second owner retained its five bubble blocks
and 19 water ticks. Both cold owner windows still matched the four
structure-free controls, and the separate pilot matched six saves.
Visible block changes, repeated concurrent changes and the execution
of these queued ticks need further coverage.

## Repeated windows after linked activation

After adding [cross-border callback delivery](bubble-edge-26.3.md#player-delivery-and-restart),
the cold windows at (1024, 1024) and (1026, 1023) each matched the four
structure-free saves on 884,736 block states and 13,824 biomes. The
first had 46 block ticks and 107 fluid ticks. The second had five block
ticks and 39 fluid ticks. All ordered lists matched, with no pending
marks in either window. The pilot comparison also matched all six
controls on the packet, lighting, heightmaps and pending work.
The [chamber window](trial-window-26.3.md#linked-activation) still has
pending work on its northern neighbor.
