# Java 26.3 downward bubble-column activation

The [read-only activation probe](activation-26.3.md) stops at a genuine
write. This separate [Java diagnostic](../../test/vanilla/LiveBubble.java)
allows one kind of change in a private sparse map. A water source above
magma can become a downward bubble column. The probe uses stock methods
for propagation, shape callbacks and tick queues. It never changes a
world or runs a server.

## Reproduce the reference

Prepare the frozen pilot and offset saves, pinned JAR and 26.3 data cache
with reports as described in [activation](activation-26.3.md).
Add a frozen 512 × 512 reference centered on blocks (16384, 16384).
Run the first command only after accepting the
[Minecraft EULA](https://www.minecraft.net/eula). Each output path must
be new. Keep all reference data local.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16384 16384 --side 512 --processors 1 --modes frozen frozen --compare --out test/runs/live263/full-one --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_bubble.py --square test/runs/live263/full-one/01-frozen --square test/runs/live263/full-one/02-frozen --out test/runs/live263/bubble
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_bubble.py -v
```

By default the [driver](../../test/vanilla/live263_bubble.py) uses the pre-activation
side of each of the six single-chunk comparisons. `--pilot` and `--offset`
override those frozen trial directories. It obtains each final observation
from an independent activated square. Repeat `--square` to require equality
with every supplied trial. With no such argument it uses
`test/runs/live263/full-one/01-frozen`. To repeat with two processors,
run the first command with `--processors 2` and a new directory, then
include its two trial paths in a fresh probe run. The probe itself uses
one reported processor and a 430 MiB JVM heap.

## State changes and pending work

For each marked source directly above magma, collect its vertical run
and all six face neighbors of every source from the pending input.
This extends the original one-block halo. The final save supplies
expectations only. Reads outside the supplied set fail.

The stock `BubbleColumnBlock.updateColumn` method requests writes with
flag 2. The adapter accepts identical states as a failed replacement
and stops upward propagation when the stock method does. For actual
replacements it requires full water to become a dragging bubble column,
checks that stock light properties and all six heightmap predicates
agree, and updates the private map before calling the following methods.

1. Run the old state's indirect shape updates.
2. Call the new state's `updateNeighbourShapes` with flags 2 and limit
   511, one below the initial recursion budget. Each immediate shape
   callback uses stock `NeighborUpdater.executeShapeUpdate`.
3. Run the new state's indirect shape updates.

The six adjacent blocks are visited west, east, north, south, down and
up. The callback direction points back to the changed cell. Water and
bubble neighbors each schedule water at delay 5, priority 0. Survival
checks on an existing bubble may read the block below it. The observed
supports remained valid. Shape callbacks that would mutate another
block, unsupported neighbors, unconfined flow and upward columns fail
the replay. Nested updates, chunk dirty tracking, client notifications,
concurrent edits and later simulation still need host handling. The
diagnostic assumes no other queued neighbor work. It does not invoke
the complete `ServerLevel.setBlock` path.

## Six comparisons with activated squares

All trials used the normal Overworld, seed 12345, easy difficulty,
structures disabled and game time 1. Two one-processor and two
two-processor square saves agreed with all six sparse results, cleared
marks and both ordered tick queues. Repeating with the second western
pilot and the same eastern trial yielded byte-identical fixtures.
The separate read-only probe still emitted the original six fixtures,
including its unresolved case, byte for byte.

| Chunk | Marks | Sparse cells | Actual changes | Initial → final block ticks | Initial → final fluid ticks | Other block differences across the chunk |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1024, 1023 | 19 | 83 | 0 | 0 → 0 | 0 → 0 | 83 |
| 1024, 1024 | 30 | 127 | 0 | 0 → 8 | 1 → 2 | 25 |
| 1024, 1025 | 35 | 178 | 0 | 0 → 5 | 0 → 0 | 268 |
| 1026, 1023 | 27 | 140 | 5 | 0 → 0 | 0 → 19 | 2 |
| 1026, 1024 | 47 | 195 | 0 | 0 → 0 | 0 → 0 | 0 |
| 1026, 1025 | 0 | 0 | 0 | 0 → 0 | 1 → 1 | 0 |

The last column counts differing states outside the sparse comparison
among 98,304 decoded cells. The trials have different request histories.
All 1,536 quart biomes and saved heightmaps agreed per chunk. Some
other chunks had differences in stored light arrays. The bubble chunk
had identical light arrays and two diorite-to-andesite differences
outside the comparison. The probe checks the observed block inputs and
queues only.

In (1026, 1023), visits 25 and 26 in zero-based order changed five cells.
At X 16419, the first column at Z 16373 changed Y 31, 32 and 33 in order.
The second at Z 16374 changed Y 31 and 32. Both stopped under granite.
There were 242 reads, 34 attempted writes and 30 callbacks. The callbacks
visited 19 water sources, five existing bubbles, three granite blocks,
two magma blocks and one stone block. Of 24 water requests, zero-based
requests 13, 16, 18, 21 and 23 duplicated earlier keys. The resulting
19 entries matched stock in order, including all coordinates and delays.

The eastern single-chunk activated save also had 11 gravel ticks at Y 39.
Each was directly above a dirt-to-sand difference at Y 38, with six
additional sand differences at Y 37. The pending chunk contained no
marks at these gravel positions. None of the four square outcomes had
the extra sand or gravel ticks. The eastern observation remains a
separate negative control. The replay cannot attribute these differences
to the bubble transition or establish the precise decoration history.

## Nine comparisons with the activated pilot

The optional `--window` mode uses two extra single-chunk frozen trials.
Keep the same pilot and offset trial directories as above. After accepting
the Minecraft EULA, run the two additional controller requests in separate
directories. The comparison itself uses only the stopped saves.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16408 16392 --side 16 --processors 1 --modes frozen --compare --out test/runs/live263/activation-dev/east --accept-eula
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16376 16392 --side 16 --processors 1 --modes frozen --compare --out test/runs/live263/activation-dev/west --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_bubble.py --window
```

The directory defaults to `test/runs/live263/bubble-window`. Override
the two pending trial directories with `--east` and `--west`. Each row
of three cases starts two chunks from its respective request. Pending
X 1023 comes from the east trial centered on chunk (1025, 1024), X 1024
from the original offset trial centered on (1026, 1024), and X 1025
from the west trial centered on (1023, 1024). Use `--pilot` to choose
the final trial centered on (1024, 1024). The checker requires that
trial's activated records for all nine coordinates. It rejects
`--square` in this mode to keep different request histories separate.

| Chunk | Mark visits | Changed cells | Tick requests | Final block / fluid ticks |
| --- | ---: | ---: | ---: | ---: |
| 1023, 1023 | 116 | 0 | 54 | 8 / 1 |
| 1023, 1024 | 40 | 2 | 3 | 0 / 3 |
| 1023, 1025 | 124 | 16 | 95 | 2 / 58 |
| 1024, 1023 | 19 | 0 | 0 | 0 / 0 |
| 1024, 1024 | 30 | 0 | 60 | 8 / 2 |
| 1024, 1025 | 35 | 0 | 30 | 5 / 0 |
| 1025, 1023 | 15 | 4 | 20 | 0 / 18 |
| 1025, 1024 | 26 | 2 | 30 | 5 / 1 |
| 1025, 1025 | 141 | 8 | 74 | 5 / 24 |

The nine replays covered 546 visits, 32 actual changes, 192 shape
callbacks and 366 scheduling attempts. They matched the sparse cells,
empty mark lists and complete ordered queues of both frozen pilot saves.
The two original fluid ticks stayed first in their respective queues.

Packed ice and blue ice kept their shape. At (1025, 1025), four bottom
sources changed into bubbles and were then visited again. In section
1, the stored run `2098, 2337, 2353, 2354, 2594, 2610` revisited the
four water coordinates interleaved with two magma blocks. Those visits
use the newly written state. Each bubble's shape updates request water
and one bubble-column block tick on the downward face. Four distinct
bubble block ticks survived at delay 5 and priority 0. Removing repeated
marks loses them.

The final pilot queues differ from the frozen 512-block squares at two
coordinates. The square saves include eight additional sand block ticks
at (1023, 1023) and five more gravel block ticks at (1023, 1025).
The eastern trial's pending inputs lack these marks. This comparison
cannot establish a single activation sequence valid for all request
orders. The [owner window comparison](window-26.3.md) measures the host
separately against the frozen squares.

## Independent sand control

The pending center pilot also contains a full chunk at (1023, 1026),
outside the nine activated chunks. It has 21 marked sand blocks. To
compare those with the activated squares, run

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_bubble.py --sand --square test/runs/live263/full-one/01-frozen --square test/runs/live263/full-one/02-frozen
```

This mode reads the center pilot and selected squares only. Its default
output is `test/runs/live263/bubble-sand/1023.1026.json`. The 157 visits
comprised 136 water blocks and 21 sand blocks. All six shape calls per
sand block requested a tick, giving 126 attempts. The final queue held
21 sand ticks at delay 2 and priority 0. A preexisting fluid tick stayed
in place. Both one-processor and both two-processor squares agreed on
the outcome. This tests sand independently of the differing mark lists
in the nine-chunk comparison.

## Fixture schema 2

Each `X.Z.json` includes the [schema 1 fields](activation-26.3.md#fixture-schema-1)
with `version` set to 2, `resolved` true and two added arrays.

| Field | Entry in event order |
| --- | --- |
| `changes` | `[visit, x, y, z, old_state_id, new_state_id, flags]` for each actual mutation |
| `callbacks` | `[visit, x, y, z, neighbor_state_id, direction, flags, limit]` for each neighbor at callback time |

The direction is lowercase. Every change has six consecutive callbacks.
`writes` includes identical replacements. `reads` preserves repeats and
`attempts` includes rejected duplicates. A missing input or failed
callback invalidates the entire probe. No fixture is emitted until all
requested comparisons pass.

## Rust transition

[`Rules::transition`](../../versions/java-26-3/src/activation/bubbles.rs)
uses a private set of positions already changed by this pass. Each
callback sees earlier downward columns while the caller's snapshot stays
unchanged. The result includes ordered before and after state IDs,
accepted tick requests and the total number of attempts. For this single-column API every write
must stay off horizontal chunk edges so all scheduled neighbors still
belong to this column. Unknown callbacks, earlier unsupported columns,
missing inputs and invalid vertical continuations defer the entire plan.
The queue-only [`Rules::plan`](activation-26.3.md#in-memory-rust-plan)
continues to reject real changes.

The caller must validate the original states, queue identities and
neighborhood again at publication. Write the replacement states, update
the two queues and clear the marks in one operation. Preserve unrelated
NBT. Existing columns, upward flows and attachment changes need separate
evidence. The [ordered window API](bubble-edge-26.3.md) covers callbacks
across a shared edge when both columns are supplied.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_BUBBLE_263 = (Resolve-Path test/runs/live263/bubble).Path
cargo test --locked --release -p crabgen-java-26-3 --lib activation::tests::stock_bubbles -- --ignored
```

All six [Rust cases](../../versions/java-26-3/src/activation/tests.rs)
matched the sparse final states, reads, writes, changes, callback
directions, attempted ticks and both final queues, including all five
changes at (1026, 1023). Synthetic cases also cover negative coordinates,
existing pending keys, edge rejection and rollback after a later failure.

Run the wider Rust checks after creating the window and sand fixtures.

```powershell
$env:CRABGEN_BUBBLE_WINDOW_263 = (Resolve-Path test/runs/live263/bubble-window).Path
$env:CRABGEN_BUBBLE_SAND_263 = (Resolve-Path test/runs/live263/bubble-sand).Path
cargo test --locked --release -p crabgen-java-26-3 --lib -- activation::tests::stock_window activation::tests::stock_sand --ignored
```

The Rust checks reproduced all nine cases, including the 32 replacements,
the effect of revisiting four bubbles, both tick lists and all scheduling
attempts. The separate sand run matched 21 sand ticks. Water and bubble
column requests at the same position have separate queue keys. Unknown
neighbor callbacks, unverified existing bubble columns and writes at
horizontal chunk edges still defer activation.

## Tuff and deepslate iron ore controls

The eastern single-chunk trial also left two full chunks at distance two
with pending source water. Use the same `--east` input as the window
test and the frozen 512-block squares as final observations.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_bubble.py --stone --square test/runs/live263/full-one/01-frozen --square test/runs/live263/full-one/02-frozen --square test/runs/live263/full-pilot/01-frozen --square test/runs/live263/full-pilot/02-frozen
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_BUBBLE_STONE_263 = (Resolve-Path test/runs/live263/bubble-stone).Path
cargo test --locked --release -p crabgen-java-26-3 --lib activation::tests::stock_stone -- --ignored
```

| Chunk | Visits | Sampled cells | New support covered | Existing fluid ticks |
| --- | ---: | ---: | --- | ---: |
| 1027, 1022 | 262 | 726 | 6 tuff | 0 |
| 1027, 1023 | 60 | 182 | 2 deepslate iron ore | 1 |

The JVM replay made no changes and requested no ticks. All four squares
matched the sparse final states, cleared marks and ordered queues. The
second chunk kept its water tick at (16434, −25, 16371) with delay 0.
The Rust transition reproduced the read and write traces and both
outcomes. These two supports now qualify as solid in the verified rules.
An unknown support can still defer the entire chunk.

## Falling blocks and caps

The [shape probe](../../test/vanilla/LiveBubbleShapes.java) calls the
stock bubble and neighbor methods on seven synthetic columns. The
[controller](../../test/vanilla/live263_bubble_shapes.py) can also
replay two natural columns and require agreement with all four
[frozen squares](square-26.3.md). The new frozen control is two chunks
from each natural sample. Use an empty output path and record only an
accepted EULA.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --side 16 --center 16472 16232 --processors 1 --modes frozen --out test/runs/live263/bubble-shapes-study/before --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_bubble_shapes.py --before test/runs/live263/bubble-shapes-study/before/01-frozen
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_BUBBLE_SHAPES_263 = (Resolve-Path test/runs/live263/bubble-shapes).Path
cargo test --locked -p crabgen-java-26-3 --lib activation::tests::shapes:: -- --include-ignored
```

For a server-free run omit the first command and the `--before` option.
Run just `activation::tests::shapes::stock_caps` with `--ignored`.
Use `--out` for a new replay directory and update the fixture variable.

A gravel or sand neighbor requests one block tick with delay 2 at normal
priority, including the cap above the last change. Another request for
an existing key leaves its original delay intact. The synthetic pending
gravel cap kept delay 11. Ice, air and ordinary solid caps stop the
column without a tick. An unsupported snow cap would destroy a block.
The probe rejects the attempt and the planner defers the whole transition.

| Chunk | Changes | Callbacks | Attempts | Final block / fluid ticks |
| --- | ---: | ---: | ---: | ---: |
| 1028, 1016 | 16 | 96 | 116 | 3 / 78 |
| 1031, 1015 | 10 | 60 | 83 | 3 / 53 |

In the first case gravel request 26 duplicated request 12. In the
second, requests 53, 55 and 58 were accepted at the west face, north
face and cap. The [Rust checks](../../versions/java-26-3/src/activation/tests/shapes.rs)
matched all nine traces, including repeated visits to upper segments.
The host must accept unmarked falling ticks only for verified neighbors
of a changed position.